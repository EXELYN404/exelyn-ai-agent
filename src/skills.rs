use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

const MAX_SKILL_BYTES: usize = 128 * 1024;
const MAX_ASSET_BYTES: usize = 256 * 1024;
const MAX_ASSETS: usize = 32;
const MAX_TAGS: usize = 32;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub slug: String,
    pub path: PathBuf,
    pub body: String,
    pub version: u32,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub triggers: Vec<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub uses: u64,
    #[serde(default)]
    pub confidence: Option<f32>,
    #[serde(default)]
    pub assets: Vec<String>,
    #[serde(default)]
    pub legacy: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SkillInput {
    pub name: String,
    pub description: String,
    pub body: String,
    pub tags: Vec<String>,
    pub triggers: Vec<String>,
    pub source: String,
    pub confidence: Option<f32>,
    pub assets: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SkillVersion {
    pub version: u32,
    pub created_at: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub current: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ValidationReport {
    pub name: String,
    pub valid: bool,
    pub version: u32,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct SkillStore {
    root: PathBuf,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct SkillMeta {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    triggers: Vec<String>,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    updated_at: String,
    #[serde(default = "default_source")]
    source: String,
    #[serde(default)]
    uses: u64,
    #[serde(default)]
    confidence: Option<f32>,
}

fn default_version() -> u32 {
    1
}

fn default_source() -> String {
    "agent".into()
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
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                let skill_path = path.join("SKILL.md");
                if skill_path.is_file() {
                    if let Ok(skill) = self.read_skill(&skill_path, false) {
                        skills.push(skill);
                    }
                }
            } else if path.extension().and_then(|value| value.to_str()) == Some("md") {
                if let Ok(skill) = self.read_skill(&path, true) {
                    skills.push(skill);
                }
            }
        }
        skills.sort_by(|left, right| {
            right
                .uses
                .cmp(&left.uses)
                .then_with(|| right.updated_at.cmp(&left.updated_at))
                .then_with(|| left.name.cmp(&right.name))
        });
        // A directory skill wins over a legacy flat file with the same slug.
        let mut seen = std::collections::HashSet::new();
        skills.retain(|skill| seen.insert(skill.slug.clone()));
        Ok(skills)
    }

    pub fn view(&self, name: &str) -> Result<Option<Skill>> {
        Ok(self
            .list()?
            .into_iter()
            .find(|skill| skill.name.eq_ignore_ascii_case(name) || skill.slug == slugify(name)))
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Skill>> {
        let query = query.trim().to_ascii_lowercase();
        let mut skills = self.list()?;
        if query.is_empty() {
            skills.truncate(limit.max(1));
            return Ok(skills);
        }
        skills.retain(|skill| score(skill, &query) > 0);
        skills.sort_by(|left, right| {
            score(right, &query)
                .cmp(&score(left, &query))
                .then_with(|| right.uses.cmp(&left.uses))
                .then_with(|| left.name.cmp(&right.name))
        });
        skills.truncate(limit.max(1));
        Ok(skills)
    }

    pub fn save(&self, input: SkillInput) -> Result<Skill> {
        let name = input.name.trim();
        let slug = slugify(name);
        if slug.is_empty() {
            return Err(anyhow!("skill name must contain letters or digits"));
        }
        let body = input.body.trim_end();
        if body.is_empty() {
            return Err(anyhow!("skill body cannot be empty"));
        }
        if body.len() > MAX_SKILL_BYTES {
            return Err(anyhow!("skill body exceeds {MAX_SKILL_BYTES} bytes"));
        }
        validate_tags(&input.tags, "tags")?;
        validate_tags(&input.triggers, "triggers")?;
        if input.assets.len() > MAX_ASSETS {
            return Err(anyhow!("a skill can have at most {MAX_ASSETS} assets"));
        }

        fs::create_dir_all(self.dir())?;
        let dir = self.dir().join(&slug);
        fs::create_dir_all(&dir)?;
        let path = dir.join("SKILL.md");
        let existing = self.view(&slug)?;
        let previous = if path.is_file() {
            Some(fs::read_to_string(&path)?)
        } else if let Some(skill) = existing.as_ref().filter(|skill| skill.legacy) {
            Some(fs::read_to_string(&skill.path)?)
        } else {
            None
        };
        let previous_skill = previous
            .as_deref()
            .map(|text| self.parse(text, &slug, &path, false))
            .transpose()?;
        let old_version = if existing.as_ref().is_some_and(|skill| skill.legacy) {
            0
        } else {
            previous_skill
                .as_ref()
                .map(|skill| skill.version)
                .unwrap_or(0)
        };
        let version = old_version.saturating_add(1).max(1);
        let now = Utc::now().to_rfc3339();
        let created_at = previous_skill
            .as_ref()
            .filter(|skill| !skill.created_at.is_empty())
            .map(|skill| skill.created_at.clone())
            .unwrap_or_else(|| now.clone());
        let uses = previous_skill.map(|skill| skill.uses).unwrap_or(0);

        if let Some(previous) = previous.as_deref() {
            let versions = dir.join("versions");
            fs::create_dir_all(&versions)?;
            let backup = versions.join(format!(
                "{}-v{}.md",
                Utc::now().format("%Y%m%d-%H%M%S"),
                old_version.max(1)
            ));
            fs::write(&backup, previous)?;
        }

        self.write_assets(&dir, &input.assets)?;
        let description = effective_description(&input.description, body);
        let meta = SkillMeta {
            name: name.to_string(),
            description: description.clone(),
            version,
            tags: clean_list(input.tags),
            triggers: clean_list(input.triggers),
            created_at,
            updated_at: now,
            source: if input.source.trim().is_empty() {
                default_source()
            } else {
                input.source.trim().to_string()
            },
            uses,
            confidence: input.confidence.map(|value| value.clamp(0.0, 1.0)),
        };
        let document = render_document(&meta, body)?;
        atomic_write(&path, document.as_bytes())?;
        if let Some(skill) = existing.as_ref().filter(|skill| skill.legacy) {
            let _ = fs::remove_file(&skill.path);
        }
        self.read_skill(&path, false)
    }

    #[allow(dead_code)]
    pub fn delete(&self, name: &str) -> Result<bool> {
        let Some(skill) = self.view(name)? else {
            return Ok(false);
        };
        let slug = skill
            .path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or(name);
        let dir = self.dir().join(slug);
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        } else {
            fs::remove_file(&skill.path)?;
        }
        Ok(true)
    }

    pub fn install(&self, name: &str, body: &str) -> Result<PathBuf> {
        self.save(SkillInput {
            name: name.to_string(),
            body: body.to_string(),
            source: "user".into(),
            ..Default::default()
        })
        .map(|skill| skill.path)
    }

    pub fn record_use(&self, name: &str) -> Result<Option<Skill>> {
        let Some(skill) = self.view(name)? else {
            return Ok(None);
        };
        if skill.legacy {
            return Ok(Some(skill));
        }
        let text = fs::read_to_string(&skill.path)?;
        let mut meta = self.parse_meta(&text).unwrap_or_default();
        meta.uses = meta.uses.saturating_add(1);
        meta.updated_at = Utc::now().to_rfc3339();
        let body = body_after_frontmatter(&text);
        let document = render_document(&meta, &body)?;
        atomic_write(&skill.path, document.as_bytes())?;
        self.view(name)
    }

    pub fn history(&self, name: &str) -> Result<Vec<SkillVersion>> {
        let Some(skill) = self.view(name)? else {
            return Err(anyhow!("skill {name:?} not found"));
        };
        let mut versions = vec![SkillVersion {
            version: skill.version,
            created_at: skill.updated_at.clone(),
            path: skill.path.clone(),
            bytes: fs::metadata(&skill.path)
                .map(|meta| meta.len())
                .unwrap_or(0),
            current: true,
        }];
        let versions_dir = self.dir().join(&skill.slug).join("versions");
        if versions_dir.exists() {
            for entry in fs::read_dir(versions_dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.extension().and_then(|value| value.to_str()) != Some("md") {
                    continue;
                }
                let version = path
                    .file_stem()
                    .and_then(|value| value.to_str())
                    .and_then(version_from_name)
                    .unwrap_or(0);
                let created_at = fs::metadata(&path)
                    .ok()
                    .and_then(|meta| meta.modified().ok())
                    .map(|time| chrono::DateTime::<Utc>::from(time).to_rfc3339())
                    .unwrap_or_default();
                versions.push(SkillVersion {
                    version,
                    created_at,
                    path: path.clone(),
                    bytes: fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0),
                    current: false,
                });
            }
        }
        versions.sort_by(|left, right| {
            right
                .version
                .cmp(&left.version)
                .then_with(|| right.current.cmp(&left.current))
        });
        versions.dedup_by_key(|version| version.version);
        Ok(versions)
    }

    pub fn rollback(&self, name: &str, version: u32) -> Result<Skill> {
        let history = self.history(name)?;
        let entry = history
            .iter()
            .find(|entry| entry.version == version)
            .ok_or_else(|| anyhow!("skill {name:?} has no version {version}"))?;
        if entry.current {
            return self
                .view(name)?
                .ok_or_else(|| anyhow!("skill {name:?} not found"));
        }
        let text = fs::read_to_string(&entry.path)?;
        let old = self.parse(&text, &slugify(name), &entry.path, false)?;
        self.save(SkillInput {
            name: old.name,
            description: old.description,
            body: old.body,
            tags: old.tags,
            triggers: old.triggers,
            source: "rollback".into(),
            confidence: old.confidence,
            assets: BTreeMap::new(),
        })
    }

    pub fn validate(&self, name: &str) -> Result<ValidationReport> {
        let skill = self
            .view(name)?
            .ok_or_else(|| anyhow!("skill {name:?} not found"))?;
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        if skill.name.trim().is_empty() {
            errors.push("name is empty".into());
        }
        if skill.description.trim().is_empty() {
            warnings.push("description is empty".into());
        }
        if skill.body.trim().is_empty() {
            errors.push("body is empty".into());
        }
        if skill.body.len() > MAX_SKILL_BYTES {
            errors.push(format!("body exceeds {MAX_SKILL_BYTES} bytes"));
        }
        if skill.body.contains('\0') {
            errors.push("body contains a NUL byte".into());
        }
        if skill.tags.len() > MAX_TAGS {
            errors.push(format!("more than {MAX_TAGS} tags"));
        }
        if skill.triggers.len() > MAX_TAGS {
            errors.push(format!("more than {MAX_TAGS} triggers"));
        }
        if skill.assets.len() > MAX_ASSETS {
            errors.push(format!("more than {MAX_ASSETS} assets"));
        }
        Ok(ValidationReport {
            name: skill.name,
            valid: errors.is_empty(),
            version: skill.version,
            errors,
            warnings,
        })
    }

    pub fn asset(&self, name: &str, relative: &str) -> Result<Option<String>> {
        let Some(skill) = self.view(name)? else {
            return Ok(None);
        };
        let root = self.dir().join(&skill.slug).join("assets");
        let relative = safe_relative(relative)?;
        let path = root.join(relative);
        if !path.is_file() {
            return Ok(None);
        }
        let root = fs::canonicalize(&root)?;
        let path = fs::canonicalize(&path)?;
        if !path.starts_with(&root) {
            return Err(anyhow!("asset escapes the skill directory"));
        }
        if fs::metadata(&path)?.len() > MAX_ASSET_BYTES as u64 {
            return Err(anyhow!("asset exceeds {MAX_ASSET_BYTES} bytes"));
        }
        Ok(Some(fs::read_to_string(path)?))
    }

    pub fn prompt_index(&self) -> String {
        let Ok(skills) = self.list() else {
            return String::new();
        };
        let mut lines = Vec::new();
        for skill in skills.iter().take(30) {
            let tags = if skill.tags.is_empty() {
                String::new()
            } else {
                format!(" [{}]", skill.tags.join(", "))
            };
            lines.push(format!(
                "- {} v{}{}: {}",
                skill.name, skill.version, tags, skill.description
            ));
        }
        lines.join("\n")
    }

    fn read_skill(&self, path: &Path, legacy: bool) -> Result<Skill> {
        let text = fs::read_to_string(path)?;
        let hint = if legacy {
            path.file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("skill")
        } else {
            path.parent()
                .and_then(|value| value.file_name())
                .and_then(|value| value.to_str())
                .unwrap_or("skill")
        };
        self.parse(&text, hint, path, legacy)
    }

    fn parse(&self, text: &str, hint: &str, path: &Path, legacy: bool) -> Result<Skill> {
        let meta = self.parse_meta(text).unwrap_or_default();
        let body = body_after_frontmatter(text);
        let name = if meta.name.trim().is_empty() {
            hint.to_string()
        } else {
            meta.name.clone()
        };
        let slug = slugify(&name);
        let description = if !meta.description.trim().is_empty() {
            meta.description.clone()
        } else {
            effective_description("", &body)
        };
        let mut assets = Vec::new();
        if !legacy {
            let assets_dir = path.parent().map(|parent| parent.join("assets"));
            if let Some(assets_dir) = assets_dir.filter(|dir| dir.is_dir()) {
                for entry in WalkDir::new(&assets_dir).follow_links(false) {
                    let Ok(entry) = entry else { continue };
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    if let Ok(relative) = entry.path().strip_prefix(&assets_dir) {
                        assets.push(relative.to_string_lossy().replace('\\', "/"));
                    }
                }
                assets.sort();
            }
        }
        Ok(Skill {
            name,
            description,
            slug,
            path: path.to_path_buf(),
            body,
            version: meta.version.max(1),
            tags: meta.tags,
            triggers: meta.triggers,
            created_at: meta.created_at,
            updated_at: meta.updated_at,
            source: meta.source,
            uses: meta.uses,
            confidence: meta.confidence,
            assets,
            legacy,
        })
    }

    fn parse_meta(&self, text: &str) -> Option<SkillMeta> {
        let frontmatter = frontmatter(text)?;
        serde_yaml::from_str::<SkillMeta>(&frontmatter).ok()
    }

    fn write_assets(&self, dir: &Path, assets: &BTreeMap<String, String>) -> Result<()> {
        if assets.is_empty() {
            return Ok(());
        }
        let mut validated = Vec::with_capacity(assets.len());
        let mut total = 0usize;
        for (name, content) in assets {
            let relative = safe_relative(name)?;
            let bytes = content.len();
            if bytes > MAX_ASSET_BYTES {
                return Err(anyhow!("asset {name:?} exceeds {MAX_ASSET_BYTES} bytes"));
            }
            total = total.saturating_add(bytes);
            validated.push((relative, content));
        }
        if total > MAX_ASSET_BYTES * 4 {
            return Err(anyhow!("skill assets are too large"));
        }
        for (relative, content) in validated {
            let path = dir.join("assets").join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            atomic_write(&path, content.as_bytes())?;
        }
        Ok(())
    }
}

fn score(skill: &Skill, query: &str) -> usize {
    let name = skill.name.to_ascii_lowercase();
    let description = skill.description.to_ascii_lowercase();
    let body = skill.body.to_ascii_lowercase();
    let mut score = 0usize;
    if name == query {
        score += 200;
    } else if name.contains(query) {
        score += 80;
    }
    if description.contains(query) {
        score += 40;
    }
    if skill
        .tags
        .iter()
        .chain(skill.triggers.iter())
        .any(|tag| tag.to_ascii_lowercase().contains(query))
    {
        score += 30;
    }
    if body.contains(query) {
        score += 10;
    }
    score
}

fn effective_description(description: &str, body: &str) -> String {
    let description = description.trim();
    if !description.is_empty() {
        return description.chars().take(240).collect();
    }
    body.lines()
        .find_map(|line| {
            let line = line.trim();
            line.strip_prefix("description:")
                .map(|value| value.trim().trim_matches('"').to_string())
        })
        .or_else(|| {
            body.lines().find_map(|line| {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    None
                } else {
                    Some(line.to_string())
                }
            })
        })
        .unwrap_or_default()
        .chars()
        .take(240)
        .collect()
}

fn frontmatter(text: &str) -> Option<String> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut yaml = String::new();
    for line in lines {
        if line.trim() == "---" {
            return Some(yaml);
        }
        yaml.push_str(line);
        yaml.push('\n');
    }
    None
}

fn body_after_frontmatter(text: &str) -> String {
    let mut lines = text.lines();
    if lines.next().map(|line| line.trim()) != Some("---") {
        return text.trim_end().to_string();
    }
    let mut rest = Vec::new();
    let mut closed = false;
    for line in lines {
        if !closed && line.trim() == "---" {
            closed = true;
            continue;
        }
        if closed {
            rest.push(line);
        }
    }
    if closed {
        rest.join("\n").trim_end().to_string()
    } else {
        text.trim_end().to_string()
    }
}

fn render_document(meta: &SkillMeta, body: &str) -> Result<String> {
    let yaml = serde_yaml::to_string(meta).context("serialize skill metadata")?;
    Ok(format!("---\n{}---\n\n{}\n", yaml, body.trim_end()))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let temp = path.with_extension(format!(
        "{}.tmp-{}",
        path.extension()
            .and_then(|value| value.to_str())
            .unwrap_or("tmp"),
        uuid::Uuid::new_v4()
    ));
    fs::write(&temp, bytes).with_context(|| format!("write {}", temp.display()))?;
    fs::rename(&temp, path).with_context(|| format!("rename {}", path.display()))?;
    Ok(())
}

fn slugify(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(64)
        .collect()
}

fn safe_relative(path: &str) -> Result<PathBuf> {
    let path = Path::new(path);
    if path.is_absolute() {
        return Err(anyhow!("asset path must be relative"));
    }
    let mut relative = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(value) => relative.push(value),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(anyhow!("asset path contains a traversal component"));
            }
        }
    }
    if relative.as_os_str().is_empty() {
        return Err(anyhow!("asset path is empty"));
    }
    Ok(relative)
}

fn validate_tags(values: &[String], label: &str) -> Result<()> {
    if values.len() > MAX_TAGS {
        return Err(anyhow!("a skill can have at most {MAX_TAGS} {label}"));
    }
    if values.iter().any(|value| value.len() > 64) {
        return Err(anyhow!("{label} entries must be at most 64 bytes"));
    }
    Ok(())
}

fn clean_list(values: Vec<String>) -> Vec<String> {
    values
        .into_iter()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .take(MAX_TAGS)
        .collect()
}

fn version_from_name(name: &str) -> Option<u32> {
    name.rsplit("-v").next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (SkillStore, PathBuf) {
        let root =
            std::env::temp_dir().join(format!("exelyn-skills-test-{}", uuid::Uuid::new_v4()));
        (SkillStore::new(&root), root)
    }

    #[test]
    fn skills_install_and_view() {
        let (store, root) = store();
        store
            .install("deploy", "# Deploy\n\nRun cargo build.")
            .unwrap();
        let skill = store.view("deploy").unwrap().unwrap();
        assert!(skill.body.contains("cargo build"));
        assert!(store.prompt_index().contains("deploy"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn versions_are_backed_up_and_can_be_rolled_back() {
        let (store, root) = store();
        let first = store
            .save(SkillInput {
                name: "Deploy".into(),
                description: "Ship safely".into(),
                body: "v1 procedure".into(),
                tags: vec!["ops".into()],
                source: "test".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(first.version, 1);
        let second = store
            .save(SkillInput {
                name: "Deploy".into(),
                description: "Ship safely".into(),
                body: "v2 procedure".into(),
                source: "test".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(second.version, 2);
        let history = store.history("deploy").unwrap();
        assert_eq!(history.len(), 2);
        assert!(history.iter().any(|entry| entry.version == 1));
        let restored = store.rollback("deploy", 1).unwrap();
        assert!(restored.body.contains("v1 procedure"));
        assert_eq!(restored.version, 3);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn assets_are_scoped_to_the_skill_directory() {
        let (store, root) = store();
        let mut assets = BTreeMap::new();
        assets.insert("run.sh".into(), "#!/bin/sh\necho ok\n".into());
        store
            .save(SkillInput {
                name: "runner".into(),
                description: "Run the check".into(),
                body: "Use run.sh".into(),
                assets,
                ..Default::default()
            })
            .unwrap();
        assert!(store.asset("runner", "run.sh").unwrap().is_some());
        assert!(store.asset("runner", "../SKILL.md").is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn legacy_flat_skill_is_still_readable() {
        let (store, root) = store();
        fs::create_dir_all(store.dir()).unwrap();
        fs::write(
            store.dir().join("old.md"),
            "# Old\n\ndescription: legacy\n\nbody",
        )
        .unwrap();
        let skill = store.view("old").unwrap().unwrap();
        assert!(skill.legacy);
        assert_eq!(skill.description, "legacy");
        let _ = fs::remove_dir_all(root);
    }
}
