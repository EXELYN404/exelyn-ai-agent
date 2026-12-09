use std::fs;
use std::path::PathBuf;

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Comment {
    pub author: String,
    pub text: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "todo")]
    pub status: String,
    #[serde(default)]
    pub assignee: Option<String>,
    #[serde(default)]
    pub comments: Vec<Comment>,
    #[serde(default)]
    pub links: Vec<String>,
    #[serde(default)]
    pub attachments: Vec<String>,
    #[serde(default)]
    pub blocked_by: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub heartbeat: Option<DateTime<Utc>>,
}

fn todo() -> String {
    "todo".into()
}

#[derive(Clone, Debug)]
pub struct KanbanStore {
    path: PathBuf,
}

impl KanbanStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            path: root.into().join("kanban.json"),
        }
    }

    fn load(&self) -> Result<Vec<Task>> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&fs::read_to_string(&self.path)?).unwrap_or_default())
    }

    fn save(&self, tasks: &[Task]) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&self.path, serde_json::to_vec_pretty(tasks)?)?;
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<Task>> {
        self.load()
    }

    pub fn show(&self, id: &str) -> Result<Task> {
        self.load()?
            .into_iter()
            .find(|task| task.id == id)
            .ok_or_else(|| anyhow!("kanban task {id:?} not found"))
    }

    pub fn create(&self, title: &str, description: &str, assignee: Option<&str>) -> Result<Task> {
        let mut tasks = self.load()?;
        let now = Utc::now();
        let task = Task {
            id: uuid::Uuid::new_v4().to_string()[..8].to_string(),
            title: title.trim().to_string(),
            description: description.to_string(),
            status: "todo".into(),
            assignee: assignee.map(str::to_string),
            comments: Vec::new(),
            links: Vec::new(),
            attachments: Vec::new(),
            blocked_by: Vec::new(),
            created_at: now,
            updated_at: now,
            heartbeat: None,
        };
        tasks.push(task.clone());
        self.save(&tasks)?;
        Ok(task)
    }

    pub fn update<F>(&self, id: &str, change: F) -> Result<Task>
    where
        F: FnOnce(&mut Task),
    {
        let mut tasks = self.load()?;
        let task = tasks
            .iter_mut()
            .find(|task| task.id == id)
            .ok_or_else(|| anyhow!("kanban task {id:?} not found"))?;
        change(task);
        task.updated_at = Utc::now();
        let updated = task.clone();
        self.save(&tasks)?;
        Ok(updated)
    }

    pub fn comment(&self, id: &str, author: &str, text: &str) -> Result<Task> {
        self.update(id, |task| {
            task.comments.push(Comment {
                author: author.to_string(),
                text: text.to_string(),
                created_at: Utc::now(),
            })
        })
    }

    pub fn link(&self, id: &str, other: &str) -> Result<Task> {
        self.update(id, |task| {
            if !task.links.contains(&other.to_string()) {
                task.links.push(other.to_string());
            }
        })
    }

    pub fn unlink(&self, id: &str, other: &str) -> Result<Task> {
        self.update(id, |task| task.links.retain(|link| link != other))
    }

    pub fn claim(&self, id: &str, assignee: &str) -> Result<Task> {
        self.update(id, |task| {
            task.assignee = Some(assignee.to_string());
            task.status = "in_progress".into();
        })
    }

    pub fn heartbeat(&self, id: &str) -> Result<Task> {
        self.update(id, |task| task.heartbeat = Some(Utc::now()))
    }

    pub fn block(&self, id: &str, reason: &str) -> Result<Task> {
        self.update(id, |task| {
            task.status = "blocked".into();
            task.description = if task.description.is_empty() {
                reason.to_string()
            } else {
                format!("{}\n\nBlocked: {reason}", task.description)
            };
        })
    }

    pub fn unblock(&self, id: &str) -> Result<Task> {
        self.update(id, |task| task.status = "todo".into())
    }

    pub fn complete(&self, id: &str) -> Result<Task> {
        self.update(id, |task| task.status = "done".into())
    }

    pub fn attach(&self, id: &str, path: &str) -> Result<Task> {
        self.update(id, |task| {
            if !task.attachments.contains(&path.to_string()) {
                task.attachments.push(path.to_string());
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tasks_move_through_the_board() {
        let root = std::env::temp_dir().join(format!("exelyn-kanban-{}", uuid::Uuid::new_v4()));
        let store = KanbanStore::new(&root);
        let task = store.create("Ship", "details", Some("lead")).unwrap();
        assert_eq!(store.list().unwrap().len(), 1);
        assert_eq!(
            store.claim(&task.id, "backend").unwrap().status,
            "in_progress"
        );
        assert_eq!(store.block(&task.id, "waiting").unwrap().status, "blocked");
        assert_eq!(store.unblock(&task.id).unwrap().status, "todo");
        assert_eq!(
            store
                .comment(&task.id, "qa", "looks good")
                .unwrap()
                .comments
                .len(),
            1
        );
        assert_eq!(store.complete(&task.id).unwrap().status, "done");
        let _ = fs::remove_dir_all(root);
    }
}
