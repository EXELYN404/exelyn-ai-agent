pub mod contradiction;

use std::fs;
use std::path::PathBuf;

use anyhow::Result;
use chrono::Utc;
use serde::Serialize;

/// Split user text into sentence-like chunks without breaking decimal times
/// such as `09.30` or version-like numbers.
pub fn sentence_chunks(text: &str) -> Vec<String> {
    let chars = text.chars().collect::<Vec<_>>();
    let mut chunks = Vec::new();
    let mut buffer = String::new();
    for (index, character) in chars.iter().enumerate() {
        buffer.push(*character);
        let decimal_dot = *character == '.'
            && chars
                .get(index + 1)
                .is_some_and(|next| next.is_ascii_digit());
        let boundary = matches!(character, '!' | '?' | '\n') || (*character == '.' && !decimal_dot);
        if boundary {
            chunks.push(std::mem::take(&mut buffer));
        }
    }
    if !buffer.trim().is_empty() {
        chunks.push(buffer);
    }
    chunks
}

#[derive(Clone, Debug, Serialize)]
pub struct MemoryStats {
    pub files: usize,
    pub entries: usize,
    pub bytes: u64,
    pub index_bytes: u64,
    pub context_chars: usize,
}

#[derive(Clone, Debug)]
pub struct MemoryStore {
    root: PathBuf,
}

impl MemoryStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn dir(&self) -> PathBuf {
        self.root.join("memory")
    }

    pub fn index_path(&self) -> PathBuf {
        self.dir().join("MEMORY.md")
    }

    pub fn user_path(&self) -> PathBuf {
        self.dir().join("USER.md")
    }

    pub fn add_user(&self, note: &str) -> Result<()> {
        fs::create_dir_all(self.dir())?;
        let line = format!(
            "- {} {}\n",
            Utc::now().format("%Y-%m-%d %H:%M"),
            note.trim()
        );
        append_with_heading(&self.user_path(), "# EXELYN AGENT user profile\n\n", &line)
    }

    pub fn add(&self, note: &str) -> Result<()> {
        fs::create_dir_all(self.dir())?;
        let line = format!(
            "- {} {}\n",
            Utc::now().format("%Y-%m-%d %H:%M"),
            note.trim()
        );
        append_with_heading(&self.index_path(), "# EXELYN AGENT memory\n\n", &line)?;
        let daily = self
            .dir()
            .join(format!("{}.md", Utc::now().format("%Y-%m-%d")));
        append_with_heading(&daily, "", &line)?;
        Ok(())
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<String>> {
        let needle = query.to_ascii_lowercase();
        let mut hits = Vec::new();
        if !self.dir().exists() {
            return Ok(hits);
        }
        for entry in fs::read_dir(self.dir())? {
            let entry = entry?;
            if entry.path().extension().and_then(|v| v.to_str()) != Some("md") {
                continue;
            }
            let text = fs::read_to_string(entry.path()).unwrap_or_default();
            for line in text.lines() {
                if line.to_ascii_lowercase().contains(&needle) {
                    hits.push(line.trim().to_string());
                    if hits.len() >= limit {
                        return Ok(hits);
                    }
                }
            }
        }
        Ok(hits)
    }

    pub fn stats(&self) -> Result<MemoryStats> {
        let mut files = 0usize;
        let mut entries = 0usize;
        let mut bytes = 0u64;
        let index_bytes = fs::metadata(self.index_path())
            .map(|meta| meta.len())
            .unwrap_or(0);
        if self.dir().exists() {
            for entry in fs::read_dir(self.dir())? {
                let entry = entry?;
                let path = entry.path();
                if path.extension().and_then(|value| value.to_str()) != Some("md") {
                    continue;
                }
                files += 1;
                let text = fs::read_to_string(&path).unwrap_or_default();
                entries += text.lines().filter(|line| line.starts_with("- ")).count();
                bytes = bytes.saturating_add(entry.metadata().map(|meta| meta.len()).unwrap_or(0));
            }
        }
        Ok(MemoryStats {
            files,
            entries,
            bytes,
            index_bytes,
            context_chars: self.context(usize::MAX).chars().count(),
        })
    }

    pub fn context(&self, limit_chars: usize) -> String {
        let mut text = String::new();
        let user = fs::read_to_string(self.user_path()).unwrap_or_default();
        let memory = fs::read_to_string(self.index_path()).unwrap_or_default();
        if !user.trim().is_empty() {
            text.push_str(&user);
            text.push('\n');
        }
        if !memory.trim().is_empty() {
            text.push_str(&memory);
        }
        if text.chars().count() > limit_chars {
            text = text.chars().take(limit_chars).collect();
        }
        text
    }
}

fn append_with_heading(path: &std::path::Path, heading: &str, line: &str) -> Result<()> {
    let mut existing = fs::read_to_string(path).unwrap_or_default();
    if existing.is_empty() && !heading.is_empty() {
        existing.push_str(heading);
    }
    existing.push_str(line);
    fs::write(path, existing)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentence_chunks_preserve_decimal_times() {
        let chunks = sentence_chunks("Meeting jam 9.30 pagi. Saya ingin hadir.");
        assert_eq!(chunks.len(), 2);
        assert!(chunks[0].contains("9.30"));
    }

    #[test]
    fn memory_adds_and_searches() {
        let root =
            std::env::temp_dir().join(format!("exelyn-memory-test-{}", uuid::Uuid::new_v4()));
        let store = MemoryStore::new(&root);
        store.add("The build uses cargo release").unwrap();
        assert!(store.search("cargo", 5).unwrap()[0].contains("cargo"));
        assert!(store.context(1000).contains("cargo"));
        let stats = store.stats().unwrap();
        assert_eq!(stats.files, 2);
        assert!(stats.entries >= 1);
        store.add_user("User prefers short answers").unwrap();
        assert!(store.user_path().exists());
        assert!(store.context(2000).contains("short answers"));
        assert_eq!(store.stats().unwrap().files, 3);
        let _ = fs::remove_dir_all(root);
    }
}
