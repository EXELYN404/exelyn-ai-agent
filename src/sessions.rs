use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::types::Message;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub checkpoints: Vec<String>,
    #[serde(default)]
    pub skill_curations: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionMeta {
    pub id: String,
    pub title: String,
    pub updated_at: DateTime<Utc>,
    pub messages: usize,
}

#[derive(Clone, Debug)]
pub struct SessionStore {
    root: PathBuf,
}

impl SessionStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn dir(&self) -> PathBuf {
        self.root.join("sessions")
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir().join(format!("{id}.json"))
    }

    pub fn create(&self, title: impl Into<String>) -> Result<Session> {
        fs::create_dir_all(self.dir())?;
        let now = Utc::now();
        let mut session = Session {
            id: uuid::Uuid::new_v4().to_string(),
            title: title.into(),
            created_at: now,
            updated_at: now,
            messages: Vec::new(),
            checkpoints: Vec::new(),
            skill_curations: 0,
        };
        self.save(&mut session)?;
        Ok(session)
    }

    pub fn save(&self, session: &mut Session) -> Result<()> {
        fs::create_dir_all(self.dir())?;
        session.updated_at = Utc::now();
        if session.title.trim().is_empty() {
            session.title = "New session".into();
        }
        let path = self.path(&session.id);
        fs::write(&path, serde_json::to_vec_pretty(session)?)
            .with_context(|| format!("write session {}", path.display()))?;
        Ok(())
    }

    pub fn load(&self, id: &str) -> Result<Option<Session>> {
        let path = self.path(id);
        if !path.exists() {
            return Ok(None);
        }
        let text = fs::read_to_string(&path)?;
        Ok(Some(serde_json::from_str(&text)?))
    }

    pub fn list(&self) -> Result<Vec<SessionMeta>> {
        let mut out = Vec::new();
        let dir = self.dir();
        if !dir.exists() {
            return Ok(out);
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|v| v.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(session) = serde_json::from_str::<Session>(&text) else {
                continue;
            };
            out.push(SessionMeta {
                id: session.id,
                title: session.title,
                updated_at: session.updated_at,
                messages: session.messages.len(),
            });
        }
        out.sort_by_key(|session| std::cmp::Reverse(session.updated_at));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_roundtrip_and_sort() {
        let root =
            std::env::temp_dir().join(format!("exelyn-session-test-{}", uuid::Uuid::new_v4()));
        let store = SessionStore::new(&root);
        let mut a = store.create("first").unwrap();
        a.messages.push(Message::user("hello"));
        store.save(&mut a).unwrap();
        let loaded = store.load(&a.id).unwrap().unwrap();
        assert_eq!(loaded.messages.len(), 1);
        assert_eq!(store.list().unwrap().len(), 1);
        let _ = fs::remove_dir_all(root);
    }
}
