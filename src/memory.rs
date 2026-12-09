use std::fs;
use std::path::PathBuf;

use anyhow::Result;
use chrono::Utc;
use serde::Serialize;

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

    pub fn add(&self, note: &str) -> Result<()> {
        fs::create_dir_all(self.dir())?;
        let line = format!(
            "- {} {}\n",
            Utc::now().format("%Y-%m-%d %H:%M"),
            note.trim()
        );
        let index = self.index_path();
        let mut existing = fs::read_to_string(&index).unwrap_or_default();
        if existing.is_empty() {
            existing.push_str("# EXELYN AGENT memory\n\n");
        }
        existing.push_str(&line);
        fs::write(index, existing)?;
        let daily = self
            .dir()
            .join(format!("{}.md", Utc::now().format("%Y-%m-%d")));
        let mut day = fs::read_to_string(&daily).unwrap_or_default();
        day.push_str(&line);
        fs::write(daily, day)?;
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
        let mut text = fs::read_to_string(self.index_path()).unwrap_or_default();
        if text.chars().count() > limit_chars {
            text = text.chars().take(limit_chars).collect();
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let _ = fs::remove_dir_all(root);
    }
}
