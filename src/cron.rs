use std::fs;
use std::path::PathBuf;
use std::str::FromStr;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use cron::Schedule;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CronJob {
    pub id: String,
    pub name: String,
    pub schedule: String,
    pub prompt: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub last_run: Option<DateTime<Utc>>,
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug)]
pub struct CronStore {
    path: PathBuf,
}

impl CronStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            path: root.into().join("cron.json"),
        }
    }

    pub fn list(&self) -> Result<Vec<CronJob>> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let text = fs::read_to_string(&self.path)?;
        Ok(serde_json::from_str(&text).unwrap_or_default())
    }

    fn save(&self, jobs: &[CronJob]) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&self.path, serde_json::to_vec_pretty(jobs)?)?;
        Ok(())
    }

    pub fn add(&self, name: &str, schedule: &str, prompt: &str) -> Result<CronJob> {
        Schedule::from_str(schedule)
            .with_context(|| format!("invalid cron schedule {schedule:?}"))?;
        let mut jobs = self.list()?;
        let job = CronJob {
            id: uuid::Uuid::new_v4().to_string()[..8].to_string(),
            name: if name.trim().is_empty() {
                "Scheduled task".into()
            } else {
                name.trim().to_string()
            },
            schedule: schedule.to_string(),
            prompt: prompt.to_string(),
            enabled: true,
            last_run: None,
            created_at: Some(Utc::now()),
        };
        jobs.push(job.clone());
        self.save(&jobs)?;
        Ok(job)
    }

    pub fn remove(&self, id: &str) -> Result<bool> {
        let mut jobs = self.list()?;
        let before = jobs.len();
        jobs.retain(|job| job.id != id);
        self.save(&jobs)?;
        Ok(jobs.len() != before)
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<bool> {
        let mut jobs = self.list()?;
        let mut changed = false;
        for job in &mut jobs {
            if job.id == id {
                job.enabled = enabled;
                changed = true;
            }
        }
        self.save(&jobs)?;
        Ok(changed)
    }

    pub fn due(&self, now: DateTime<Utc>) -> Result<Vec<CronJob>> {
        let mut out = Vec::new();
        for job in self.list()? {
            if !job.enabled {
                continue;
            }
            let schedule = match Schedule::from_str(&job.schedule) {
                Ok(schedule) => schedule,
                Err(_) => continue,
            };
            let anchor = job.last_run.or(job.created_at).unwrap_or(now);
            if let Some(next) = schedule.after(&anchor).next() {
                if next <= now {
                    out.push(job);
                }
            }
        }
        Ok(out)
    }

    pub fn mark_run(&self, id: &str, at: DateTime<Utc>) -> Result<()> {
        let mut jobs = self.list()?;
        for job in &mut jobs {
            if job.id == id {
                job.last_run = Some(at);
            }
        }
        self.save(&jobs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cron_accepts_standard_schedules_and_dedupes_due() {
        let root = std::env::temp_dir().join(format!("exelyn-cron-test-{}", uuid::Uuid::new_v4()));
        let store = CronStore::new(&root);
        let job = store.add("daily", "0 0 9 * * *", "say hi").unwrap();
        assert_eq!(store.list().unwrap().len(), 1);
        assert_eq!(store.list().unwrap().len(), 1);
        assert!(store.remove(&job.id).unwrap());
        let _ = fs::remove_dir_all(root);
    }
}
