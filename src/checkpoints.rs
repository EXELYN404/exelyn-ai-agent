use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckpointInfo {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub label: String,
    pub session: String,
    pub workspace: String,
    pub files: usize,
    pub bytes: u64,
    pub skipped: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    path: String,
    existed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Manifest {
    info: CheckpointInfo,
    entries: Vec<Entry>,
}

#[derive(Clone, Debug)]
pub struct CheckpointStore {
    root: PathBuf,
}

impl CheckpointStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn create(
        &self,
        workspace: &Path,
        session: &str,
        label: &str,
        max_files: usize,
        max_bytes: u64,
    ) -> Result<CheckpointInfo> {
        if !workspace.is_dir() {
            return Err(anyhow!(
                "workspace is not a directory: {}",
                workspace.display()
            ));
        }
        let id = format!(
            "{}-{}",
            Utc::now().format("%Y%m%d-%H%M%S"),
            &uuid::Uuid::new_v4().to_string()[..8]
        );
        let backup = self.root.join(&id).join("files");
        fs::create_dir_all(&backup)?;
        let mut entries = Vec::new();
        let mut bytes = 0u64;
        let mut skipped = 0usize;
        for entry in WalkDir::new(workspace)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| !ignored(entry.path()))
        {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let Ok(relative) = path.strip_prefix(workspace) else {
                continue;
            };
            let Some(relative) = relative.to_str() else {
                skipped += 1;
                continue;
            };
            let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
            if entries.len() >= max_files || bytes.saturating_add(size) > max_bytes {
                skipped += 1;
                continue;
            }
            let destination = backup.join(relative);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
            }
            match fs::copy(path, &destination) {
                Ok(_) => {
                    entries.push(Entry {
                        path: relative.replace('\\', "/"),
                        existed: true,
                    });
                    bytes = bytes.saturating_add(size);
                }
                Err(_) => skipped += 1,
            }
        }
        let info = CheckpointInfo {
            id: id.clone(),
            created_at: Utc::now(),
            label: label.to_string(),
            session: session.to_string(),
            workspace: workspace.display().to_string(),
            files: entries.len(),
            bytes,
            skipped,
        };
        let manifest = Manifest {
            info: info.clone(),
            entries,
        };
        let manifest_path = self.root.join(&id).join("manifest.json");
        fs::write(&manifest_path, serde_json::to_vec_pretty(&manifest)?)
            .with_context(|| format!("write checkpoint {}", manifest_path.display()))?;
        Ok(info)
    }

    pub fn list(&self) -> Result<Vec<CheckpointInfo>> {
        let mut out = Vec::new();
        if !self.root.exists() {
            return Ok(out);
        }
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let manifest = entry.path().join("manifest.json");
            let Ok(text) = fs::read_to_string(manifest) else {
                continue;
            };
            if let Ok(manifest) = serde_json::from_str::<Manifest>(&text) {
                out.push(manifest.info);
            }
        }
        out.sort_by_key(|info| std::cmp::Reverse(info.created_at));
        Ok(out)
    }

    pub fn latest(&self) -> Result<Option<CheckpointInfo>> {
        Ok(self.list()?.into_iter().next())
    }

    pub fn restore(&self, id: &str, purge_extra: bool) -> Result<CheckpointInfo> {
        if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains("..") {
            return Err(anyhow!("invalid checkpoint id"));
        }
        let dir = self.root.join(id);
        let text = fs::read_to_string(dir.join("manifest.json"))
            .with_context(|| format!("checkpoint {id} not found"))?;
        let manifest: Manifest = serde_json::from_str(&text)?;
        if purge_extra && manifest.info.skipped > 0 {
            return Err(anyhow!(
                "checkpoint skipped {} files; refusing to purge because those files were not backed up",
                manifest.info.skipped
            ));
        }
        let workspace = PathBuf::from(&manifest.info.workspace);
        let mut known = HashSet::new();
        for entry in &manifest.entries {
            let relative = Path::new(&entry.path);
            if relative.is_absolute()
                || relative
                    .components()
                    .any(|component| matches!(component, Component::ParentDir))
            {
                continue;
            }
            known.insert(entry.path.clone());
            let target = workspace.join(relative);
            if !target.starts_with(&workspace) {
                continue;
            }
            if entry.existed {
                let backup = dir.join("files").join(&entry.path);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(&backup, &target)
                    .with_context(|| format!("restore {}", target.display()))?;
            } else {
                let _ = fs::remove_file(&target);
            }
        }
        if purge_extra {
            for entry in WalkDir::new(&workspace)
                .follow_links(false)
                .into_iter()
                .filter_entry(|entry| !ignored(entry.path()))
            {
                let Ok(entry) = entry else {
                    continue;
                };
                if !entry.file_type().is_file() {
                    continue;
                }
                let Ok(relative) = entry.path().strip_prefix(&workspace) else {
                    continue;
                };
                let relative = relative.to_str().unwrap_or("").replace('\\', "/");
                if !known.contains(&relative) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Ok(manifest.info)
    }
}

fn ignored(path: &Path) -> bool {
    path.components().any(|component| {
        matches!(
            component.as_os_str().to_str(),
            Some(".git" | "target" | "node_modules" | "checkpoints")
        )
    })
}

pub fn default_store() -> CheckpointStore {
    CheckpointStore::new(crate::config::home_root().join("checkpoints"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purge_refuses_when_the_snapshot_skipped_files() {
        let root =
            std::env::temp_dir().join(format!("exelyn-checkpoint-test-{}", uuid::Uuid::new_v4()));
        let workspace = root.join("workspace");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::write(workspace.join("keep.txt"), "keep").unwrap();
        let store = CheckpointStore::new(root.join("checkpoints"));
        let info = store
            .create(&workspace, "test", "skipped", 0, 1024)
            .unwrap();
        assert!(info.skipped > 0);
        let error = store.restore(&info.id, true).unwrap_err().to_string();
        assert!(error.contains("refusing to purge"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn checkpoint_restores_files_and_can_purge_new_files() {
        let root = std::env::temp_dir().join(format!("exelyn-cp-test-{}", uuid::Uuid::new_v4()));
        let workspace = root.join("workspace");
        fs::create_dir_all(&workspace).unwrap();
        fs::write(workspace.join("a.txt"), "original").unwrap();
        let store = CheckpointStore::new(root.join("checkpoints"));
        let info = store
            .create(&workspace, "s1", "test", 100, 1_000_000)
            .unwrap();
        assert_eq!(info.files, 1);
        fs::write(workspace.join("a.txt"), "changed").unwrap();
        fs::write(workspace.join("b.txt"), "new").unwrap();
        store.restore(&info.id, false).unwrap();
        assert_eq!(
            fs::read_to_string(workspace.join("a.txt")).unwrap(),
            "original"
        );
        assert!(workspace.join("b.txt").exists());
        store.restore(&info.id, true).unwrap();
        assert!(!workspace.join("b.txt").exists());
        assert_eq!(store.list().unwrap().len(), 1);
        let _ = fs::remove_dir_all(root);
    }
}
