use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use chrono::{
    DateTime, Datelike, Local, LocalResult, NaiveDate, NaiveTime, TimeZone, Utc, Weekday,
};
use regex::Regex;
use rusqlite::{params, Connection};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::memory::contradiction::database_path;

#[derive(Clone, Debug, Serialize)]
pub struct SmartReminder {
    pub id: i64,
    pub created_at: String,
    pub due_at: String,
    pub remind_at: String,
    pub summary: String,
    pub context: String,
    pub source: String,
    pub session_id: String,
    pub status: String,
}

impl SmartReminder {
    pub fn due_local(&self) -> Option<DateTime<Local>> {
        DateTime::parse_from_rfc3339(&self.due_at)
            .ok()
            .map(|date| date.with_timezone(&Local))
    }

    #[allow(dead_code)]
    pub fn remind_local(&self) -> Option<DateTime<Local>> {
        DateTime::parse_from_rfc3339(&self.remind_at)
            .ok()
            .map(|date| date.with_timezone(&Local))
    }
}

#[derive(Clone)]
pub struct LifeAssistant {
    conn: Arc<Mutex<Connection>>,
}

impl LifeAssistant {
    pub fn new(root: impl AsRef<Path>) -> Result<Self> {
        let path = database_path(root.as_ref());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&path)
            .with_context(|| format!("open intelligence database {}", path.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(SCHEMA)?;
        conn.pragma_update(None, "user_version", 2)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| anyhow!("intelligence database lock poisoned"))
    }

    /// Extract natural-language schedules from one user message and persist
    /// them with the surrounding conversation as context. No model is used.
    pub fn observe(
        &self,
        text: &str,
        context: &str,
        source: &str,
        session_id: &str,
    ) -> Result<Vec<SmartReminder>> {
        let now = Local::now();
        let mut inserted = Vec::new();
        for candidate in extract_reminders(text, now) {
            if let Some(reminder) = self.insert(
                &candidate.summary,
                candidate.due_at,
                candidate.remind_at,
                context,
                source,
                session_id,
            )? {
                inserted.push(reminder);
            }
        }
        Ok(inserted)
    }

    #[allow(dead_code)]
    pub fn add_manual(
        &self,
        summary: &str,
        due_at: DateTime<Local>,
        context: &str,
        source: &str,
        session_id: &str,
    ) -> Result<SmartReminder> {
        let due = due_at.with_timezone(&Utc);
        let remind = due - chrono::Duration::minutes(30);
        self.insert(summary, due, remind, context, source, session_id)?
            .ok_or_else(|| anyhow!("reminder already exists"))
    }

    fn insert(
        &self,
        summary: &str,
        due_at: DateTime<Utc>,
        remind_at: DateTime<Utc>,
        context: &str,
        source: &str,
        session_id: &str,
    ) -> Result<Option<SmartReminder>> {
        let summary = summary.trim();
        if summary.chars().count() < 4 {
            return Ok(None);
        }
        let summary = summary.chars().take(400).collect::<String>();
        let fingerprint = fingerprint(&summary, due_at);
        let now = Utc::now().to_rfc3339();
        let conn = self.lock()?;
        let changed = conn.execute(
            "INSERT OR IGNORE INTO smart_reminders
             (created_at, due_at, remind_at, summary, context, source, session_id, status, fingerprint)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8)",
            params![
                now,
                due_at.to_rfc3339(),
                remind_at.to_rfc3339(),
                summary,
                context.chars().take(6000).collect::<String>(),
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

    fn by_id(&self, id: i64) -> Result<Option<SmartReminder>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT id, created_at, due_at, remind_at, summary, context, source, session_id, status
             FROM smart_reminders WHERE id = ?1",
            params![id],
            row_to_reminder,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn due(&self, now: DateTime<Local>) -> Result<Vec<SmartReminder>> {
        let conn = self.lock()?;
        let mut statement = conn.prepare(
            "SELECT id, created_at, due_at, remind_at, summary, context, source, session_id, status
             FROM smart_reminders
             WHERE status = 'pending' AND remind_at <= ?1
             ORDER BY remind_at ASC LIMIT 20",
        )?;
        let rows = statement.query_map(params![now.with_timezone(&Utc).to_rfc3339()], |row| {
            row_to_reminder(row)
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn mark_notified(&self, id: i64) -> Result<bool> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE smart_reminders
             SET status = 'notified', notified_at = ?1
             WHERE id = ?2 AND status = 'pending'",
            params![Utc::now().to_rfc3339(), id],
        )?;
        Ok(changed > 0)
    }

    pub fn upcoming(&self, limit: usize) -> Result<Vec<SmartReminder>> {
        let conn = self.lock()?;
        let mut statement = conn.prepare(
            "SELECT id, created_at, due_at, remind_at, summary, context, source, session_id, status
             FROM smart_reminders
             WHERE status = 'pending' OR (status = 'notified' AND due_at >= ?1)
             ORDER BY due_at ASC LIMIT ?2",
        )?;
        let rows = statement.query_map(
            params![Utc::now().to_rfc3339(), limit.clamp(1, 50) as i64],
            row_to_reminder,
        )?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn remove(&self, id: i64) -> Result<bool> {
        let conn = self.lock()?;
        let changed = conn.execute("DELETE FROM smart_reminders WHERE id = ?1", params![id])?;
        Ok(changed > 0)
    }

    pub fn count(&self) -> Result<i64> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT COUNT(*) FROM smart_reminders
             WHERE status = 'pending' OR (status = 'notified' AND due_at >= ?1)",
            params![Utc::now().to_rfc3339()],
            |row| row.get(0),
        )
        .map_err(Into::into)
    }
}

use rusqlite::OptionalExtension;

fn row_to_reminder(row: &rusqlite::Row<'_>) -> rusqlite::Result<SmartReminder> {
    Ok(SmartReminder {
        id: row.get(0)?,
        created_at: row.get(1)?,
        due_at: row.get(2)?,
        remind_at: row.get(3)?,
        summary: row.get(4)?,
        context: row.get(5)?,
        source: row.get(6)?,
        session_id: row.get(7)?,
        status: row.get(8)?,
    })
}

#[derive(Debug)]
struct ExtractedReminder {
    summary: String,
    due_at: DateTime<Utc>,
    remind_at: DateTime<Utc>,
}

fn extract_reminders(text: &str, now: DateTime<Local>) -> Vec<ExtractedReminder> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for raw in crate::memory::sentence_chunks(text) {
        let summary = raw
            .trim()
            .trim_start_matches(['-', '*', '•', ' '])
            .trim()
            .to_string();
        if summary.chars().count() < 8 {
            continue;
        }
        let Some((due, lead_minutes)) = parse_when(&summary, now) else {
            continue;
        };
        let remind = due - chrono::Duration::minutes(lead_minutes);
        if due < now.with_timezone(&Utc) - chrono::Duration::minutes(5) {
            continue;
        }
        let key = format!("{}-{}", normalized(&summary), due.to_rfc3339());
        if !seen.insert(key) {
            continue;
        }
        out.push(ExtractedReminder {
            summary: summary.chars().take(400).collect(),
            due_at: due,
            remind_at: remind,
        });
        if out.len() >= 4 {
            break;
        }
    }
    out
}

fn parse_when(sentence: &str, now: DateTime<Local>) -> Option<(DateTime<Utc>, i64)> {
    let lower = sentence.to_ascii_lowercase();
    let time = parse_time(&lower);
    let date = parse_date(&lower, now, time);
    if time.is_none() && date.is_none() {
        return None;
    }
    let time = time.unwrap_or_else(|| NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    let date = date.unwrap_or_else(|| {
        let today = now.date_naive();
        if now.time() > time {
            today.succ_opt().unwrap_or(today)
        } else {
            today
        }
    });
    let local = match Local.from_local_datetime(&date.and_time(time)) {
        LocalResult::Single(value) => value,
        LocalResult::Ambiguous(value, _) => value,
        LocalResult::None => return None,
    };
    let lead_minutes = parse_lead_minutes(&lower).unwrap_or(30);
    Some((local.with_timezone(&Utc), lead_minutes))
}

fn parse_time(lower: &str) -> Option<NaiveTime> {
    static JAM: OnceLock<Regex> = OnceLock::new();
    static COLON: OnceLock<Regex> = OnceLock::new();
    let jam = JAM
        .get_or_init(|| Regex::new(r"\b(?:jam|pukul|at)\s*(\d{1,2})(?:[:.](\d{2}))?\b").unwrap());
    let colon = COLON.get_or_init(|| Regex::new(r"\b(\d{1,2}):(\d{2})\b").unwrap());
    let captures = jam.captures(lower).or_else(|| colon.captures(lower))?;
    let mut hour: u32 = captures.get(1)?.as_str().parse().ok()?;
    let minute: u32 = captures
        .get(2)
        .map(|value| value.as_str().parse().ok())
        .unwrap_or(Some(0))?;
    if hour > 23 || minute > 59 {
        return None;
    }
    let after = captures
        .get(0)
        .map(|value| &lower[value.end()..])
        .unwrap_or("");
    if hour < 12
        && (after.contains("malam")
            || after.contains("sore")
            || after.contains("pm")
            || (after.contains("siang") && hour < 11))
    {
        hour += 12;
    }
    NaiveTime::from_hms_opt(hour, minute, 0)
}

fn parse_date(lower: &str, now: DateTime<Local>, time: Option<NaiveTime>) -> Option<NaiveDate> {
    static ISO: OnceLock<Regex> = OnceLock::new();
    static DMY: OnceLock<Regex> = OnceLock::new();
    static TANGGAL: OnceLock<Regex> = OnceLock::new();
    let iso = ISO.get_or_init(|| Regex::new(r"\b(\d{4})-(\d{1,2})-(\d{1,2})\b").unwrap());
    let dmy =
        DMY.get_or_init(|| Regex::new(r"\b(\d{1,2})[/-](\d{1,2})(?:[/-](\d{2,4}))?\b").unwrap());
    let tanggal = TANGGAL.get_or_init(|| Regex::new(r"\btanggal\s+(\d{1,2})\b").unwrap());

    if let Some(captures) = iso.captures(lower) {
        let year: i32 = captures.get(1)?.as_str().parse().ok()?;
        let month: u32 = captures.get(2)?.as_str().parse().ok()?;
        let day: u32 = captures.get(3)?.as_str().parse().ok()?;
        if let Some(date) = NaiveDate::from_ymd_opt(year, month, day) {
            return Some(date);
        }
    }
    if let Some(captures) = dmy.captures(lower) {
        let day: u32 = captures.get(1)?.as_str().parse().ok()?;
        let month: u32 = captures.get(2)?.as_str().parse().ok()?;
        let year: i32 = captures
            .get(3)
            .map(|value| value.as_str().parse::<i32>().ok())
            .unwrap_or(Some(now.year()))?;
        let year = if year < 100 { 2000 + year } else { year };
        if let Some(date) = NaiveDate::from_ymd_opt(year, month, day) {
            return Some(date);
        }
    }
    if let Some(captures) = tanggal.captures(lower) {
        let day: u32 = captures.get(1)?.as_str().parse().ok()?;
        let current = now.date_naive();
        if day >= current.day() {
            if let Some(date) = NaiveDate::from_ymd_opt(current.year(), current.month(), day) {
                return Some(date);
            }
        }
        let (year, month) = if current.month() == 12 {
            (current.year() + 1, 1)
        } else {
            (current.year(), current.month() + 1)
        };
        return NaiveDate::from_ymd_opt(year, month, day);
    }
    let today = now.date_naive();
    if lower.contains("lusa") {
        return today.checked_add_days(chrono::Days::new(2));
    }
    if lower.contains("besok") {
        return today.checked_add_days(chrono::Days::new(1));
    }
    if lower.contains("minggu depan") {
        return today.checked_add_days(chrono::Days::new(7));
    }
    if lower.contains("hari ini") {
        return Some(today);
    }
    for (name, weekday) in [
        ("senin", Weekday::Mon),
        ("selasa", Weekday::Tue),
        ("rabu", Weekday::Wed),
        ("kamis", Weekday::Thu),
        ("jumat", Weekday::Fri),
        ("jum'at", Weekday::Fri),
        ("sabtu", Weekday::Sat),
        ("minggu", Weekday::Sun),
    ] {
        if lower.contains(name) {
            let mut delta = (weekday.num_days_from_monday() as i64
                - today.weekday().num_days_from_monday() as i64
                + 7)
                % 7;
            if delta == 0 {
                if time.is_some_and(|value| value > now.time()) {
                    return Some(today);
                }
                delta = 7;
            }
            return today.checked_add_days(chrono::Days::new(delta as u64));
        }
    }
    None
}

fn parse_lead_minutes(lower: &str) -> Option<i64> {
    static LEAD: OnceLock<Regex> = OnceLock::new();
    let lead = LEAD.get_or_init(|| Regex::new(r"(\d{1,3})\s*(menit|jam)\s*sebelum").unwrap());
    let captures = lead.captures(lower)?;
    let amount: i64 = captures.get(1)?.as_str().parse().ok()?;
    let unit = captures.get(2)?.as_str();
    Some((if unit == "jam" { amount * 60 } else { amount }).clamp(0, 1440))
}

fn normalized(text: &str) -> String {
    text.to_ascii_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn fingerprint(summary: &str, due_at: DateTime<Utc>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(normalized(summary).as_bytes());
    hasher.update(b":");
    hasher.update(due_at.to_rfc3339().as_bytes());
    format!("{:x}", hasher.finalize())
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS smart_reminders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at TEXT NOT NULL,
    due_at TEXT NOT NULL,
    remind_at TEXT NOT NULL,
    summary TEXT NOT NULL,
    context TEXT NOT NULL DEFAULT '',
    source TEXT NOT NULL DEFAULT 'tui',
    session_id TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'pending',
    notified_at TEXT,
    fingerprint TEXT NOT NULL UNIQUE
);
CREATE INDEX IF NOT EXISTS idx_smart_reminders_due
    ON smart_reminders(status, remind_at);
CREATE INDEX IF NOT EXISTS idx_smart_reminders_due_at
    ON smart_reminders(due_at);
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Timelike};

    fn at() -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 12, 9, 10, 0, 0)
            .single()
            .unwrap()
    }

    fn store() -> LifeAssistant {
        let root = std::env::temp_dir().join(format!("exelyn-life-test-{}", uuid::Uuid::new_v4()));
        LifeAssistant::new(root).unwrap()
    }

    #[test]
    fn parses_indonesian_relative_schedule() {
        let due = extract_reminders("Meeting besok jam 9 pagi dengan tim produk.", at());
        assert_eq!(due.len(), 1);
        let local = due[0].due_at.with_timezone(&Local);
        assert_eq!(
            local.date_naive(),
            NaiveDate::from_ymd_opt(2026, 12, 10).unwrap()
        );
        assert_eq!(local.hour(), 9);
        assert_eq!(
            due[0].remind_at,
            due[0].due_at - chrono::Duration::minutes(30)
        );
    }

    #[test]
    fn parses_absolute_deadline() {
        let due = extract_reminders("Deadline laporan 2026-12-12 jam 17:00.", at());
        assert_eq!(due.len(), 1);
        let local = due[0].due_at.with_timezone(&Local);
        assert_eq!(local.hour(), 17);
    }

    #[test]
    fn ignores_non_schedule_text() {
        assert!(extract_reminders("Saya suka kopi dan senang menulis.", at()).is_empty());
    }

    #[test]
    fn reopens_existing_reminder_database() {
        let root =
            std::env::temp_dir().join(format!("exelyn-life-reopen-{}", uuid::Uuid::new_v4()));
        {
            let store = LifeAssistant::new(&root).unwrap();
            store
                .observe("Rapat besok jam 9 pagi.", "a", "tui", "s1")
                .unwrap();
        }
        let reopened = LifeAssistant::new(&root).unwrap();
        assert_eq!(reopened.upcoming(5).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn due_and_notified_lifecycle() {
        let store = store();
        let now = Local::now();
        let due = store
            .observe(
                "Ingatkan saya rapat jam 9 besok.",
                "konteks rapat",
                "tui",
                "s1",
            )
            .unwrap();
        assert_eq!(due.len(), 1);
        let id = due[0].id;
        assert_eq!(store.due(now + chrono::Duration::days(2)).unwrap().len(), 1);
        assert!(store.mark_notified(id).unwrap());
        assert!(store
            .due(now + chrono::Duration::days(2))
            .unwrap()
            .is_empty());
        assert!(store.remove(id).unwrap());
    }
}
