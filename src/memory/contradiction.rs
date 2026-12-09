use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const DB_FILE: &str = "exelyn.db";
const MAX_CAPSULES_PER_MESSAGE: usize = 6;

pub fn database_path(root: &Path) -> PathBuf {
    root.join(DB_FILE)
}

#[derive(Clone, Debug, Serialize)]
pub struct Capsule {
    pub id: i64,
    pub created_at: String,
    pub topic: String,
    pub kind: String,
    pub content: String,
    pub context: String,
    pub source: String,
    pub session_id: String,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Contradiction {
    pub capsule_id: i64,
    pub old_created_at: String,
    pub old_kind: String,
    pub old_content: String,
    pub new_content: String,
    pub reason: String,
    pub similarity: f32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Observation {
    pub inserted: Vec<Capsule>,
    pub contradictions: Vec<Contradiction>,
}

#[derive(Clone)]
pub struct CapsuleStore {
    conn: Arc<Mutex<Connection>>,
}

impl CapsuleStore {
    pub fn new(root: impl AsRef<Path>) -> Result<Self> {
        let path = database_path(root.as_ref());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&path)
            .with_context(|| format!("open intelligence database {}", path.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(SCHEMA)?;
        conn.pragma_update(None, "user_version", 1)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| anyhow!("intelligence database lock poisoned"))
    }

    /// Extract important user statements locally and compare them with older
    /// capsules using SQLite FTS5. No model tokens are spent on this pass.
    pub fn observe(
        &self,
        text: &str,
        context: &str,
        source: &str,
        session_id: &str,
    ) -> Result<Observation> {
        let candidates = extract_capsules(text);
        let mut observation = Observation::default();
        for candidate in candidates {
            let similar = self.search(&candidate.content, 6)?;
            for old in similar {
                if normalized(&old.content) == normalized(&candidate.content) {
                    continue;
                }
                if let Some((reason, similarity)) = contradiction_between(&old, &candidate) {
                    observation.contradictions.push(Contradiction {
                        capsule_id: old.id,
                        old_created_at: old.created_at,
                        old_kind: old.kind,
                        old_content: old.content,
                        new_content: candidate.content.clone(),
                        reason,
                        similarity,
                    });
                    if observation.contradictions.len() >= 3 {
                        break;
                    }
                }
            }
            if let Some(capsule) = self.insert(
                &candidate.content,
                &candidate.kind,
                &candidate.topic,
                context,
                source,
                session_id,
            )? {
                observation.inserted.push(capsule);
            }
        }
        observation.contradictions.sort_by(|a, b| {
            b.similarity
                .partial_cmp(&a.similarity)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        observation
            .contradictions
            .dedup_by_key(|item| item.capsule_id);
        observation.contradictions.truncate(3);
        Ok(observation)
    }

    pub fn add(
        &self,
        content: &str,
        kind: &str,
        topic: &str,
        context: &str,
        source: &str,
        session_id: &str,
    ) -> Result<Capsule> {
        self.insert(content, kind, topic, context, source, session_id)?
            .ok_or_else(|| anyhow!("capsule already exists"))
    }

    fn insert(
        &self,
        content: &str,
        kind: &str,
        topic: &str,
        context: &str,
        source: &str,
        session_id: &str,
    ) -> Result<Option<Capsule>> {
        let content = content.trim();
        if content.chars().count() < 8 {
            return Ok(None);
        }
        let content = content.chars().take(500).collect::<String>();
        let fingerprint = fingerprint(&content, kind);
        let now = Utc::now().to_rfc3339();
        let conn = self.lock()?;
        let changed = conn.execute(
            "INSERT OR IGNORE INTO memory_capsules
             (created_at, topic, kind, content, context, source, session_id, fingerprint, active)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1)",
            params![
                now,
                topic.chars().take(100).collect::<String>(),
                kind,
                content,
                context.chars().take(5000).collect::<String>(),
                source,
                session_id,
                fingerprint
            ],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        let id = conn.last_insert_rowid();
        drop(conn);
        self.by_id(id)
    }

    fn by_id(&self, id: i64) -> Result<Option<Capsule>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, created_at, topic, kind, content, context, source, session_id, active
             FROM memory_capsules WHERE id = ?1",
            params![id],
            row_to_capsule,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Capsule>> {
        let query = fts_query(query);
        if query.is_empty() {
            return self.recent(limit);
        }
        let conn = self.lock()?;
        let mut statement = conn.prepare(
            "SELECT c.id, c.created_at, c.topic, c.kind, c.content, c.context,
                    c.source, c.session_id, c.active
             FROM memory_capsules c
             JOIN memory_capsules_fts f ON f.rowid = c.id
             WHERE memory_capsules_fts MATCH ?1 AND c.active = 1
             ORDER BY bm25(memory_capsules_fts)
             LIMIT ?2",
        )?;
        let rows =
            statement.query_map(params![query, limit.clamp(1, 50) as i64], row_to_capsule)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn recent(&self, limit: usize) -> Result<Vec<Capsule>> {
        let conn = self.lock()?;
        let mut statement = conn.prepare(
            "SELECT id, created_at, topic, kind, content, context, source, session_id, active
             FROM memory_capsules WHERE active = 1
             ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit.clamp(1, 50) as i64], row_to_capsule)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn remove(&self, id: i64) -> Result<bool> {
        let conn = self.lock()?;
        let changed = conn.execute("DELETE FROM memory_capsules WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    pub fn count(&self) -> Result<i64> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT COUNT(*) FROM memory_capsules WHERE active = 1",
            [],
            |row| row.get(0),
        )
        .map_err(Into::into)
    }
}

fn row_to_capsule(row: &rusqlite::Row<'_>) -> rusqlite::Result<Capsule> {
    Ok(Capsule {
        id: row.get(0)?,
        created_at: row.get(1)?,
        topic: row.get(2)?,
        kind: row.get(3)?,
        content: row.get(4)?,
        context: row.get(5)?,
        source: row.get(6)?,
        session_id: row.get(7)?,
        active: row.get::<_, i64>(8)? != 0,
    })
}

#[derive(Debug)]
struct Candidate {
    content: String,
    kind: String,
    topic: String,
}

fn extract_capsules(text: &str) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in crate::memory::sentence_chunks(text) {
        let sentence = raw
            .trim()
            .trim_start_matches(['-', '*', '•', ' '])
            .trim()
            .to_string();
        if sentence.chars().count() < 10 {
            continue;
        }
        let Some(kind) = classify(&sentence) else {
            continue;
        };
        let normalized = normalized(&sentence);
        if normalized.len() < 8 || !seen.insert(normalized) {
            continue;
        }
        out.push(Candidate {
            topic: topic_from(&sentence),
            content: sentence.chars().take(500).collect(),
            kind: kind.to_string(),
        });
        if out.len() >= MAX_CAPSULES_PER_MESSAGE {
            break;
        }
    }
    out
}

fn classify(sentence: &str) -> Option<&'static str> {
    let text = sentence.to_ascii_lowercase();
    let rules = [
        "jangan ",
        "tidak boleh",
        "harus ",
        "wajib",
        "selalu ",
        "tidak pernah",
        "never ",
        "always ",
        "aturan",
        "rule ",
        "hanya ",
    ];
    if rules.iter().any(|cue| text.contains(cue)) {
        return Some("rule");
    }
    let preferences = [
        "saya suka",
        "saya tidak suka",
        "saya lebih suka",
        "prefer",
        "favorit",
        "favourite",
        "i like",
        "i prefer",
        "i hate",
    ];
    if preferences.iter().any(|cue| text.contains(cue)) {
        return Some("preference");
    }
    let commitments = [
        "saya akan",
        "saya berjanji",
        "saya janji",
        "komitmen",
        "commit",
        "target",
        "deadline",
        "tenggat",
        "mulai ",
        "berhenti ",
        "saya harus",
        "saya tidak akan",
    ];
    if commitments.iter().any(|cue| text.contains(cue)) {
        return Some("commitment");
    }
    let targets = [
        "saya ingin",
        "saya mau",
        "saya berencana",
        "target saya",
        "goal saya",
        "impian",
        "cita-cita",
        "saya bermimpi",
    ];
    if targets.iter().any(|cue| text.contains(cue)) {
        return Some("target");
    }
    let statements = [
        "nama saya",
        "saya tinggal",
        "saya bekerja",
        "proyek saya",
        "saya memakai",
        "saya menggunakan",
        "saya punya",
        "saya memiliki",
        "my name",
        "i live",
        "i work",
        "i use",
    ];
    if statements.iter().any(|cue| text.contains(cue)) {
        return Some("statement");
    }
    let plans = [
        "rencana",
        "besok",
        "lusa",
        "minggu depan",
        "agenda",
        "jadwal",
        "ingatkan",
        "remind",
        "catat",
        "ingat ",
        "note ",
        "plan ",
        "meeting",
        "rapat",
    ];
    if plans.iter().any(|cue| text.contains(cue)) {
        return Some("plan");
    }
    None
}

fn topic_from(text: &str) -> String {
    let words = tokenize(text)
        .into_iter()
        .filter(|word| !is_stopword(word))
        .take(3)
        .collect::<Vec<_>>();
    if words.is_empty() {
        "general".into()
    } else {
        words.join(" ").chars().take(80).collect()
    }
}

fn contradiction_between(old: &Capsule, new: &Candidate) -> Option<(String, f32)> {
    let old_tokens = meaningful_tokens(&old.content);
    let new_tokens = meaningful_tokens(&new.content);
    if old_tokens.is_empty() || new_tokens.is_empty() {
        return None;
    }
    let shared = old_tokens.intersection(&new_tokens).count();
    let denominator = old_tokens.len().min(new_tokens.len()).max(1);
    let similarity = shared as f32 / denominator as f32;
    if shared < 2 || similarity < 0.32 {
        return None;
    }
    let old_negative = has_negation(&old.content);
    let new_negative = has_negation(&new.content);
    if old_negative != new_negative {
        return Some(("polaritas pernyataan berbeda".into(), similarity));
    }
    let old_values = values(&old.content);
    let new_values = values(&new.content);
    if !old_values.is_empty() && !new_values.is_empty() && old_values != new_values {
        return Some(("nilai atau tanggal yang disebut berbeda".into(), similarity));
    }
    if opposite_pair(&old.content, &new.content) {
        return Some(("arah aturan atau preferensi berbeda".into(), similarity));
    }
    if matches!(old.kind.as_str(), "rule" | "preference" | "commitment")
        && matches!(new.kind.as_str(), "rule" | "preference" | "commitment")
        && similarity >= 0.62
    {
        return Some((
            "pernyataan baru bertentangan dengan catatan lama".into(),
            similarity,
        ));
    }
    None
}

fn opposite_pair(a: &str, b: &str) -> bool {
    let a = a.to_ascii_lowercase();
    let b = b.to_ascii_lowercase();
    let pairs = [
        ("selalu", "berhenti"),
        ("selalu", "jangan"),
        ("suka", "benci"),
        ("aktif", "nonaktif"),
        ("setuju", "menolak"),
        ("boleh", "tidak boleh"),
        ("ingin", "tidak ingin"),
    ];
    pairs.iter().any(|(left, right)| {
        (a.contains(left) && b.contains(right)) || (a.contains(right) && b.contains(left))
    })
}

fn has_negation(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [
        "tidak", "bukan", "jangan", "tanpa", "belum", "never", "not ", "no ",
    ]
    .iter()
    .any(|word| text.contains(word))
}

fn values(text: &str) -> Vec<String> {
    static VALUE: OnceLock<Regex> = OnceLock::new();
    let regex = VALUE.get_or_init(|| Regex::new(r"\b\d{1,4}(?:[:./-]\d{1,4})*\b").unwrap());
    let mut values = regex
        .find_iter(text)
        .map(|item| item.as_str().to_string())
        .collect::<Vec<_>>();
    values.sort();
    values.dedup();
    values
}

fn meaningful_tokens(text: &str) -> BTreeSet<String> {
    tokenize(text)
        .into_iter()
        .filter(|word| word.len() >= 3 && !is_stopword(word))
        .collect()
}

fn tokenize(text: &str) -> Vec<String> {
    text.to_ascii_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn is_stopword(word: &str) -> bool {
    matches!(
        word,
        "yang"
            | "dan"
            | "untuk"
            | "dengan"
            | "dari"
            | "saya"
            | "aku"
            | "kamu"
            | "kita"
            | "kami"
            | "ini"
            | "itu"
            | "akan"
            | "sudah"
            | "belum"
            | "tidak"
            | "bukan"
            | "jangan"
            | "pada"
            | "dalam"
            | "adalah"
            | "atau"
            | "juga"
            | "karena"
            | "agar"
            | "supaya"
            | "bisa"
            | "dapat"
            | "mau"
            | "ingin"
            | "ada"
            | "the"
            | "and"
            | "for"
            | "with"
            | "that"
            | "this"
            | "you"
            | "are"
            | "was"
            | "were"
            | "have"
            | "has"
            | "from"
            | "into"
            | "your"
            | "our"
            | "not"
    )
}

fn normalized(text: &str) -> String {
    text.to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|character: char| !character.is_alphanumeric())
        .to_string()
}

fn fingerprint(content: &str, kind: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(kind.as_bytes());
    hasher.update(b":");
    hasher.update(normalized(content).as_bytes());
    format!("{:x}", hasher.finalize())
}

fn fts_query(text: &str) -> String {
    let mut terms = tokenize(text)
        .into_iter()
        .filter(|word| word.len() >= 2 && !is_stopword(word))
        .collect::<Vec<_>>();
    terms.dedup();
    terms.truncate(8);
    terms
        .iter()
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" OR ")
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS memory_capsules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at TEXT NOT NULL,
    topic TEXT NOT NULL DEFAULT 'general',
    kind TEXT NOT NULL DEFAULT 'statement',
    content TEXT NOT NULL,
    context TEXT NOT NULL DEFAULT '',
    source TEXT NOT NULL DEFAULT 'agent',
    session_id TEXT NOT NULL DEFAULT '',
    fingerprint TEXT NOT NULL UNIQUE,
    active INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS idx_memory_capsules_created
    ON memory_capsules(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_memory_capsules_active
    ON memory_capsules(active, id DESC);
CREATE VIRTUAL TABLE IF NOT EXISTS memory_capsules_fts USING fts5(
    content,
    context,
    topic,
    kind,
    content='memory_capsules',
    content_rowid='id',
    tokenize='unicode61 remove_diacritics 2'
);
CREATE TRIGGER IF NOT EXISTS memory_capsules_ai
AFTER INSERT ON memory_capsules BEGIN
    INSERT INTO memory_capsules_fts(rowid, content, context, topic, kind)
    VALUES (new.id, new.content, new.context, new.topic, new.kind);
END;
CREATE TRIGGER IF NOT EXISTS memory_capsules_ad
AFTER DELETE ON memory_capsules BEGIN
    INSERT INTO memory_capsules_fts(memory_capsules_fts, rowid, content, context, topic, kind)
    VALUES ('delete', old.id, old.content, old.context, old.topic, old.kind);
END;
CREATE TRIGGER IF NOT EXISTS memory_capsules_au
AFTER UPDATE ON memory_capsules BEGIN
    INSERT INTO memory_capsules_fts(memory_capsules_fts, rowid, content, context, topic, kind)
    VALUES ('delete', old.id, old.content, old.context, old.topic, old.kind);
    INSERT INTO memory_capsules_fts(rowid, content, context, topic, kind)
    VALUES (new.id, new.content, new.context, new.topic, new.kind);
END;
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> CapsuleStore {
        let root =
            std::env::temp_dir().join(format!("exelyn-capsule-test-{}", uuid::Uuid::new_v4()));
        CapsuleStore::new(root).unwrap()
    }

    #[test]
    fn extracts_and_searches_capsules() {
        let store = store();
        let observation = store
            .observe(
                "Saya selalu memakai cargo fmt sebelum commit. Ingat, jangan push ke main.",
                "diskusi workflow",
                "tui",
                "s1",
            )
            .unwrap();
        assert!(observation.inserted.len() >= 2);
        let target = store
            .observe("Saya ingin menguasai Rust async.", "target", "tui", "s1")
            .unwrap();
        assert_eq!(target.inserted[0].kind, "target");
        let hits = store.search("cargo commit", 5).unwrap();
        assert!(!hits.is_empty());
        assert!(store.count().unwrap() >= 2);
    }

    #[test]
    fn reopens_existing_database_and_keeps_fts_in_sync() {
        let root =
            std::env::temp_dir().join(format!("exelyn-capsule-reopen-{}", uuid::Uuid::new_v4()));
        {
            let store = CapsuleStore::new(&root).unwrap();
            store
                .observe("Saya selalu memakai rustfmt.", "a", "tui", "s1")
                .unwrap();
        }
        let reopened = CapsuleStore::new(&root).unwrap();
        assert!(!reopened.search("rustfmt", 5).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn detects_negation_contradiction_with_time_evidence() {
        let store = store();
        store
            .observe(
                "Saya suka memakai vim untuk mengedit kode.",
                "awal",
                "tui",
                "s1",
            )
            .unwrap();
        let observation = store
            .observe(
                "Saya tidak suka memakai vim untuk mengedit kode.",
                "lanjutan",
                "tui",
                "s1",
            )
            .unwrap();
        assert!(!observation.contradictions.is_empty());
        assert!(observation.contradictions[0].old_content.contains("vim"));
        assert!(!observation.contradictions[0].old_created_at.is_empty());
    }

    #[test]
    fn duplicate_capsules_are_ignored() {
        let store = store();
        let first = store
            .observe("Saya akan mengirim laporan besok.", "a", "tui", "s1")
            .unwrap();
        let second = store
            .observe("Saya akan mengirim laporan besok.", "b", "tui", "s1")
            .unwrap();
        assert_eq!(first.inserted.len(), 1);
        assert!(second.inserted.is_empty());
    }

    #[test]
    fn remove_deletes_the_fts_row() {
        let store = store();
        let observation = store
            .observe("Saya selalu memakai rustfmt.", "a", "tui", "s1")
            .unwrap();
        let id = observation.inserted[0].id;
        assert!(store.remove(id).unwrap());
        assert!(store.search("rustfmt", 5).unwrap().is_empty());
    }
}
