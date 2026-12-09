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
            if is_subagent_session(&session) {
                continue;
            }
            out.push(SessionMeta {
                id: session.id.clone(),
                title: display_title(&session),
                updated_at: session.updated_at,
                messages: session.messages.len(),
            });
        }
        out.sort_by_key(|session| std::cmp::Reverse(session.updated_at));
        Ok(out)
    }
}

/// Older sessions could inherit the system prompt as their title because the
/// first stored user turn was introspective. Prefer a real user request when
/// presenting the session list, and keep the fallback unique per session.
fn is_subagent_session(session: &Session) -> bool {
    session.id.contains("-sub-") || session.id.contains("/sub-")
}

pub fn display_title(session: &Session) -> String {
    let stored = session.title.trim();
    if stored == "New session" {
        return stored.to_string();
    }
    if !stored.is_empty() && !is_system_title(stored) {
        return truncate_title(stored);
    }
    for message in &session.messages {
        if message.role != "user" {
            continue;
        }
        let candidate = truncate_title(message.content.as_deref().unwrap_or(""));
        if !candidate.is_empty() && !is_system_title(&candidate) {
            return candidate;
        }
    }
    let short = session.id.get(..8).unwrap_or(&session.id);
    format!("Session {short}")
}

pub fn is_system_title(value: &str) -> bool {
    let value = value.trim_start().to_ascii_lowercase();
    value.starts_with("you are the exelyn")
        || value.starts_with("you are exelyn")
        || (value.starts_with("you are ")
            && (value.contains("agent") || value.contains("assistant")))
}

fn truncate_title(value: &str) -> String {
    let line = value
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    if line.chars().count() > 56 {
        format!("{}…", line.chars().take(56).collect::<String>())
    } else {
        line.to_string()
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

    #[test]
    fn system_prompt_title_is_replaced_by_the_first_user_request() {
        let root =
            std::env::temp_dir().join(format!("exelyn-session-title-{}", uuid::Uuid::new_v4()));
        let store = SessionStore::new(&root);
        let mut session = store
            .create("You are the EXELYN agent. You have persistent memory.")
            .unwrap();
        session
            .messages
            .push(Message::user("Fix the login redirect"));
        store.save(&mut session).unwrap();

        assert_eq!(store.list().unwrap()[0].title, "Fix the login redirect");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn subagent_sessions_are_hidden_from_the_roster() {
        let root =
            std::env::temp_dir().join(format!("exelyn-session-sub-{}", uuid::Uuid::new_v4()));
        let store = SessionStore::new(&root);
        let mut session = store.create("New session").unwrap();
        let original = session.id.clone();
        session.id = "main-sub-1-researcher".into();
        store.save(&mut session).unwrap();
        let _ = fs::remove_file(root.join("sessions").join(format!("{original}.json")));

        assert!(store.list().unwrap().is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn system_prompt_title_without_a_user_request_gets_a_unique_fallback() {
        let root =
            std::env::temp_dir().join(format!("exelyn-session-fallback-{}", uuid::Uuid::new_v4()));
        let store = SessionStore::new(&root);
        store
            .create("You are the EXELYN agent. You have persistent memory.")
            .unwrap();

        let title = store.list().unwrap()[0].title.clone();
        assert!(title.starts_with("Session "));
        assert_ne!(
            title,
            "You are the EXELYN agent. You have persistent memory."
        );
        let _ = fs::remove_dir_all(root);
    }
}
