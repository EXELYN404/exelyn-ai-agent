use std::fs;
use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
    pub body: String,
}

#[derive(Clone, Debug)]
pub struct SkillStore {
    root: PathBuf,
}

impl SkillStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn dir(&self) -> PathBuf {
        self.root.join("skills")
    }

    pub fn list(&self) -> Result<Vec<Skill>> {
        let mut skills = Vec::new();
        let dir = self.dir();
        if !dir.exists() {
            return Ok(skills);
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|v| v.to_str()) != Some("md") {
                continue;
            }
            let Ok(body) = fs::read_to_string(&path) else {
                continue;
            };
            let name = path
                .file_stem()
                .and_then(|v| v.to_str())
                .unwrap_or("skill")
                .to_string();
            let description = body
                .lines()
                .find_map(|line| line.strip_prefix("description:"))
                .map(|v| v.trim().trim_matches('"').to_string())
                .unwrap_or_else(|| {
                    body.lines()
                        .find(|line| {
                            !line.trim().is_empty()
                                && !line.starts_with("---")
                                && !line.starts_with("name:")
                        })
                        .unwrap_or("")
                        .trim_start_matches('#')
                        .trim()
                        .to_string()
                });
            skills.push(Skill {
                name,
                description,
                path,
                body,
            });
        }
        skills.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(skills)
    }

    pub fn view(&self, name: &str) -> Result<Option<Skill>> {
        Ok(self
            .list()?
            .into_iter()
            .find(|skill| skill.name.eq_ignore_ascii_case(name)))
    }

    pub fn install(&self, name: &str, body: &str) -> Result<PathBuf> {
        fs::create_dir_all(self.dir())?;
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let path = self.dir().join(format!("{safe}.md"));
        fs::write(&path, body)?;
        Ok(path)
    }

    pub fn prompt_index(&self) -> String {
        match self.list() {
            Ok(skills) if !skills.is_empty() => skills
                .iter()
                .map(|skill| format!("- {}: {}", skill.name, skill.description))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skills_install_and_view() {
        let root =
            std::env::temp_dir().join(format!("exelyn-skills-test-{}", uuid::Uuid::new_v4()));
        let store = SkillStore::new(&root);
        store
            .install("deploy", "# Deploy\n\nRun cargo build.")
            .unwrap();
        let skill = store.view("deploy").unwrap().unwrap();
        assert!(skill.body.contains("cargo build"));
        assert!(store.prompt_index().contains("deploy"));
        let _ = fs::remove_dir_all(root);
    }
}
