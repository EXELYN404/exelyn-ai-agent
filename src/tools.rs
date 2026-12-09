use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use regex::Regex;
use serde_json::{json, Value};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use walkdir::WalkDir;

use crate::approvals::ApprovalCenter;
use crate::checkpoints::CheckpointStore;
use crate::cron::CronStore;
use crate::mcp::McpManager;
use crate::memory::MemoryStore;
use crate::sessions::SessionStore;
use crate::skills::{SkillInput, SkillStore};
use crate::types::{AgentEvent, ToolOutcome};

const MAX_OUTPUT: usize = 32_000;

#[derive(Clone)]
pub struct Toolbox {
    pub cwd: PathBuf,
    pub memory: MemoryStore,
    pub skills: SkillStore,
    pub cron: CronStore,
    pub sessions: SessionStore,
    pub approvals: Arc<ApprovalCenter>,
    pub mcp: McpManager,
    pub checkpoints: CheckpointStore,
}

impl Toolbox {
    pub fn new(
        cwd: PathBuf,
        memory: MemoryStore,
        skills: SkillStore,
        cron: CronStore,
        sessions: SessionStore,
        approvals: Arc<ApprovalCenter>,
    ) -> Self {
        Self {
            cwd,
            memory,
            skills,
            cron,
            sessions,
            approvals,
            mcp: McpManager::default(),
            checkpoints: crate::checkpoints::default_store(),
        }
    }

    pub fn with_mcp(mut self, mcp: McpManager) -> Self {
        self.mcp = mcp;
        self
    }

    pub fn with_checkpoints(mut self, checkpoints: CheckpointStore) -> Self {
        self.checkpoints = checkpoints;
        self
    }

    pub async fn execute(
        &self,
        agent: &str,
        name: &str,
        args: &str,
        _events: &tokio::sync::mpsc::UnboundedSender<AgentEvent>,
    ) -> ToolOutcome {
        let value: Value =
            match serde_json::from_str(if args.trim().is_empty() { "{}" } else { args }) {
                Ok(value) => value,
                Err(error) => {
                    return ToolOutcome::err(
                        format!("invalid JSON arguments: {error}"),
                        "invalid arguments",
                    )
                }
            };
        if name.starts_with("mcp__") {
            let read_only = self.mcp.is_read_only(name).await;
            let label = if read_only { "mcp_read" } else { "mcp" };
            let approved = match self
                .approvals
                .ask(
                    agent,
                    label,
                    &format!("{name} {}", args.trim()),
                    &format!("MCP tool call: {name}"),
                )
                .await
            {
                Ok(approved) => approved,
                Err(error) => return ToolOutcome::err(error.to_string(), "mcp: approval error"),
            };
            if !approved {
                return ToolOutcome::err("denied by approval policy", "mcp: denied");
            }
            return match self.mcp.call(name, value).await {
                Ok(outcome) => outcome,
                Err(error) => ToolOutcome::err(error.to_string(), error.to_string()),
            };
        }
        let result = match name {
            "bash" => self.bash(agent, &value).await,
            "read_file" => self.read_file(&value),
            "write_file" => self.write_file(agent, &value).await,
            "edit_file" => self.edit_file(agent, &value).await,
            "list_dir" => self.list_dir(&value),
            "search_files" => self.search_files(&value),
            "web_search" => self.web_search(&value).await,
            "web_fetch" => self.web_fetch(&value).await,
            "memory_add" => self.memory_add(&value),
            "memory_search" => self.memory_search(&value),
            "memory_stats" => self.memory_stats(),
            "checkpoint_create" => self.checkpoint_create(&value),
            "checkpoint_list" => self.checkpoint_list(),
            "checkpoint_restore" => self.checkpoint_restore(agent, &value).await,
            "session_search" => self.session_search(&value),
            "skill_list" => self.skill_list(),
            "skill_view" => self.skill_view(&value),
            "skill_create" => self.skill_create(&value),
            "skill_search" => self.skill_search(&value),
            "skill_history" => self.skill_history(&value),
            "skill_rollback" => self.skill_rollback(agent, &value).await,
            "skill_validate" => self.skill_validate(&value),
            "skill_asset" => self.skill_asset(&value),
            "cron_add" => self.cron_add(&value),
            "cron_list" => self.cron_list(),
            "cron_remove" => self.cron_remove(&value),
            "todo_write" => self.todo_write(&value),
            "delegate" => Err(anyhow!("delegate is executed by the runtime")),
            other => Err(anyhow!("unknown tool {other}")),
        };
        match result {
            Ok(outcome) => outcome,
            Err(error) => ToolOutcome::err(error.to_string(), error.to_string()),
        }
    }

    async fn bash(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        let command = arg_str(value, "command")?;
        let timeout = value
            .get("timeout_secs")
            .and_then(Value::as_u64)
            .unwrap_or(120)
            .clamp(1, 600);
        if !self
            .approvals
            .ask(agent, "bash", &command, "Shell command")
            .await?
        {
            return Ok(ToolOutcome::err("denied by approval policy", "denied"));
        }
        let mut child = Command::new("bash")
            .arg("-lc")
            .arg(&command)
            .current_dir(&self.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("spawn bash for {command:?}"))?;

        let mut stdout = child.stdout.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let read = async {
            let (a, b) = tokio::join!(stdout.read_to_end(&mut out), stderr.read_to_end(&mut err));
            a?;
            b?;
            Ok::<(), std::io::Error>(())
        };
        let status = match tokio::time::timeout(Duration::from_secs(timeout), async {
            read.await?;
            child.wait().await
        })
        .await
        {
            Ok(Ok(status)) => status,
            Ok(Err(error)) => return Err(error.into()),
            Err(_) => {
                let _ = child.kill().await;
                return Ok(ToolOutcome::err(
                    format!("command timed out after {timeout}s: {command}"),
                    format!("timeout {timeout}s"),
                ));
            }
        };
        let stdout = truncate(&String::from_utf8_lossy(&out));
        let stderr = truncate(&String::from_utf8_lossy(&err));
        let ok = status.success();
        let mut text = String::new();
        if !stdout.is_empty() {
            text.push_str(&stdout);
        }
        if !stderr.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&stderr);
        }
        if text.is_empty() {
            text = format!("(no output, exit {})", status.code().unwrap_or(-1));
        }
        let display = format!(
            "{} · exit {}",
            first_line(&command, 72),
            status
                .code()
                .map(|v| v.to_string())
                .unwrap_or_else(|| "signal".into())
        );
        Ok(ToolOutcome {
            ok,
            content: text,
            display,
        })
    }

    fn memory_stats(&self) -> Result<ToolOutcome> {
        let stats = self.memory.stats()?;
        Ok(ToolOutcome::ok(
            serde_json::to_string_pretty(&stats)?,
            format!(
                "memory · {} entries in {} files",
                stats.entries, stats.files
            ),
        ))
    }

    fn checkpoint_create(&self, value: &Value) -> Result<ToolOutcome> {
        let label = value
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("manual checkpoint");
        let info = self
            .checkpoints
            .create(&self.cwd, "agent", label, 4_000, 25 * 1024 * 1024)?;
        Ok(ToolOutcome::ok(
            serde_json::to_string_pretty(&info)?,
            format!("checkpoint · {} · {} files", info.id, info.files),
        ))
    }

    fn checkpoint_list(&self) -> Result<ToolOutcome> {
        let checkpoints = self.checkpoints.list()?;
        Ok(ToolOutcome::ok(
            serde_json::to_string_pretty(&checkpoints)?,
            format!("checkpoints · {}", checkpoints.len()),
        ))
    }

    async fn checkpoint_restore(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        let id = arg_str(value, "id")?;
        let purge = value.get("purge").and_then(Value::as_bool).unwrap_or(false);
        if !self
            .approvals
            .ask(
                agent,
                "checkpoint_restore",
                &format!("{id} purge={purge}"),
                "Restore workspace from checkpoint",
            )
            .await?
        {
            return Ok(ToolOutcome::err(
                "denied by approval policy",
                "checkpoint: denied",
            ));
        }
        let info = self.checkpoints.restore(&id, purge)?;
        Ok(ToolOutcome::ok(
            serde_json::to_string_pretty(&info)?,
            format!("checkpoint restored · {}", info.id),
        ))
    }

    fn read_file(&self, value: &Value) -> Result<ToolOutcome> {
        let path = self.resolve(&arg_str(value, "path")?);
        let mut text =
            std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        let start = value
            .get("start_line")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .max(1) as usize;
        let end = value
            .get("end_line")
            .and_then(Value::as_u64)
            .map(|v| v as usize);
        if text.lines().count() > 2000 || start > 1 || end.is_some() {
            let lines: Vec<_> = text.lines().enumerate().collect();
            let last = end.unwrap_or(lines.len()).min(lines.len());
            let mut selected = String::new();
            for (index, line) in lines
                .iter()
                .skip(start - 1)
                .take(last.saturating_sub(start - 1))
            {
                selected.push_str(&format!("{:>5}  {}\n", index + 1, line));
            }
            text = selected;
        }
        Ok(ToolOutcome::ok(
            truncate(&text),
            format!("{} · {} bytes", path.display(), text.len()),
        ))
    }

    async fn write_file(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        let path = self.resolve(&arg_str(value, "path")?);
        let content = value.get("content").and_then(Value::as_str).unwrap_or("");
        if !self
            .approvals
            .ask(
                agent,
                "write_file",
                &path.display().to_string(),
                "Write file",
            )
            .await?
        {
            return Ok(ToolOutcome::err("denied by approval policy", "denied"));
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, content)?;
        Ok(ToolOutcome::ok(
            format!("wrote {} bytes to {}", content.len(), path.display()),
            format!("write {} · {} bytes", path.display(), content.len()),
        ))
    }

    async fn edit_file(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        let path = self.resolve(&arg_str(value, "path")?);
        let old = arg_str(value, "old")?;
        let new = arg_str(value, "new")?;
        let shown = path
            .strip_prefix(&self.cwd)
            .unwrap_or(&path)
            .display()
            .to_string();
        if !self
            .approvals
            .ask(agent, "edit_file", &shown, "Edit file")
            .await?
        {
            return Ok(ToolOutcome::err("denied by approval policy", "denied"));
        }
        let text = std::fs::read_to_string(&path)?;
        if !text.contains(&old) {
            return Ok(ToolOutcome::err(
                format!("pattern not found in {}", path.display()),
                "edit failed: pattern not found",
            ));
        }
        let updated = text.replacen(&old, &new, 1);
        std::fs::write(&path, &updated)?;
        Ok(ToolOutcome::ok(
            format!("edited {}", path.display()),
            format!("edit {} · {} replacement", path.display(), 1),
        ))
    }

    fn list_dir(&self, value: &Value) -> Result<ToolOutcome> {
        let path = self.resolve(value.get("path").and_then(Value::as_str).unwrap_or("."));
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&path)? {
            let entry = entry?;
            let ty = if entry.file_type()?.is_dir() {
                "dir "
            } else {
                "file"
            };
            entries.push(format!("{ty} {}", entry.file_name().to_string_lossy()));
        }
        entries.sort();
        Ok(ToolOutcome::ok(
            truncate(&entries.join("\n")),
            format!("{} · {} entries", path.display(), entries.len()),
        ))
    }

    fn search_files(&self, value: &Value) -> Result<ToolOutcome> {
        let pattern = arg_str(value, "pattern")?;
        let regex = Regex::new(&pattern).with_context(|| format!("invalid regex {pattern:?}"))?;
        let root = self.resolve(value.get("path").and_then(Value::as_str).unwrap_or("."));
        let max = value
            .get("max_results")
            .and_then(Value::as_u64)
            .unwrap_or(80)
            .clamp(1, 500) as usize;
        let mut hits = Vec::new();
        for entry in WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| !is_ignored(entry.path()))
            .flatten()
        {
            if hits.len() >= max {
                break;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            for (number, line) in text.lines().enumerate() {
                if regex.is_match(line) {
                    hits.push(format!(
                        "{}:{}: {}",
                        entry.path().display(),
                        number + 1,
                        line.trim()
                    ));
                    if hits.len() >= max {
                        break;
                    }
                }
            }
        }
        Ok(ToolOutcome::ok(
            truncate(&hits.join("\n")),
            format!("search {pattern:?} · {} hits", hits.len()),
        ))
    }

    async fn web_search(&self, value: &Value) -> Result<ToolOutcome> {
        let query = arg_str(value, "query")?;
        let max = value
            .get("max_results")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .clamp(1, 10) as usize;
        let url = format!(
            "https://html.duckduckgo.com/html/?q={}",
            urlencoding::encode(&query)
        );
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;
        let html = client
            .get(&url)
            .header(
                "User-Agent",
                "Mozilla/5.0 (X11; Linux x86_64) exelyn-agent/0.1",
            )
            .send()
            .await?
            .text()
            .await?;
        let title_re = Regex::new(r#"class="result__a"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#)?;
        let snippet_re = Regex::new(r#"class="result__snippet"[^>]*>(.*?)</"#)?;
        let titles: Vec<_> = title_re.captures_iter(&html).collect();
        let snippets: Vec<_> = snippet_re.captures_iter(&html).collect();
        let mut results = Vec::new();
        for (index, cap) in titles.iter().take(max).enumerate() {
            let link = decode_ddg_url(cap.get(1).map(|v| v.as_str()).unwrap_or(""));
            let title = strip_html(cap.get(2).map(|v| v.as_str()).unwrap_or(""));
            let snippet = snippets
                .get(index)
                .and_then(|c| c.get(1))
                .map(|v| strip_html(v.as_str()))
                .unwrap_or_default();
            results.push(format!(
                "{}. {}\n   {}\n   {}",
                index + 1,
                title,
                link,
                snippet
            ));
        }
        if results.is_empty() {
            return Ok(ToolOutcome::err(
                "web search returned no parseable results (the search page may be rate-limited)",
                "web search: no results",
            ));
        }
        Ok(ToolOutcome::ok(
            results.join("\n\n"),
            format!("web search {query:?} · {} results", results.len()),
        ))
    }

    async fn web_fetch(&self, value: &Value) -> Result<ToolOutcome> {
        let url = arg_str(value, "url")?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;
        let resp = client
            .get(&url)
            .header(
                "User-Agent",
                "Mozilla/5.0 (X11; Linux x86_64) exelyn-agent/0.1",
            )
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        let text = strip_html(&body);
        Ok(ToolOutcome::ok(
            truncate(&text),
            format!("fetch {url} · HTTP {status} · {} chars", text.len()),
        ))
    }

    fn memory_add(&self, value: &Value) -> Result<ToolOutcome> {
        let note = arg_str(value, "note")?;
        let scope = value
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or("memory");
        if scope == "user" {
            self.memory.add_user(&note)?;
        } else {
            self.memory.add(&note)?;
        }
        Ok(ToolOutcome::ok(
            format!("remembered ({scope}): {note}"),
            format!("{scope} memory updated"),
        ))
    }

    fn memory_search(&self, value: &Value) -> Result<ToolOutcome> {
        let query = arg_str(value, "query")?;
        let hits = self.memory.search(&query, 20)?;
        Ok(ToolOutcome::ok(
            if hits.is_empty() {
                "no matching memories".to_string()
            } else {
                hits.join("\n")
            },
            format!("memory search {query:?} · {} hits", hits.len()),
        ))
    }

    fn session_search(&self, value: &Value) -> Result<ToolOutcome> {
        let query = arg_str(value, "query")?;
        let limit = value
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(12)
            .clamp(1, 40) as usize;
        let needle = query.to_ascii_lowercase();
        let mut hits = Vec::new();
        for meta in self.sessions.list()? {
            if hits.len() >= limit {
                break;
            }
            let Some(session) = self.sessions.load(&meta.id)? else {
                continue;
            };
            for message in &session.messages {
                let Some(content) = &message.content else {
                    continue;
                };
                if !content.to_ascii_lowercase().contains(&needle) {
                    continue;
                }
                let snippet = content
                    .lines()
                    .find(|line| line.to_ascii_lowercase().contains(&needle))
                    .unwrap_or(content)
                    .trim();
                hits.push(format!(
                    "[{}] {} ({}): {}",
                    &session.id[..8.min(session.id.len())],
                    session.title,
                    message.role,
                    snippet.chars().take(260).collect::<String>()
                ));
                if hits.len() >= limit {
                    break;
                }
            }
        }
        Ok(ToolOutcome::ok(
            if hits.is_empty() {
                "no matching session messages".to_string()
            } else {
                hits.join("\n")
            },
            format!("session search {query:?} · {} hits", hits.len()),
        ))
    }

    fn skill_create(&self, value: &Value) -> Result<ToolOutcome> {
        let name = arg_str(value, "name")?;
        let description = value
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");
        let body = arg_str(value, "body")?;
        let mut assets = BTreeMap::new();
        if let Some(map) = value.get("assets").and_then(Value::as_object) {
            for (path, content) in map {
                if let Some(content) = content.as_str() {
                    assets.insert(path.clone(), content.to_string());
                }
            }
        }
        let skill = self.skills.save(SkillInput {
            name,
            description: description.to_string(),
            body,
            tags: string_array(value, "tags"),
            triggers: string_array(value, "triggers"),
            source: "agent".into(),
            confidence: value
                .get("confidence")
                .and_then(Value::as_f64)
                .map(|v| v as f32),
            assets,
        })?;
        Ok(ToolOutcome::ok(
            serde_json::to_string_pretty(&skill)?,
            format!("skill {} v{} saved", skill.name, skill.version),
        ))
    }

    fn skill_list(&self) -> Result<ToolOutcome> {
        let skills = self.skills.list()?;
        let body = if skills.is_empty() {
            "no skills installed".to_string()
        } else {
            skills
                .iter()
                .map(|skill| {
                    let tags = if skill.tags.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", skill.tags.join(", "))
                    };
                    format!(
                        "{} v{} ({} uses){}{} — {}",
                        skill.name,
                        skill.version,
                        skill.uses,
                        tags,
                        if skill.assets.is_empty() {
                            String::new()
                        } else {
                            format!(" +{} assets", skill.assets.len())
                        },
                        skill.description
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        Ok(ToolOutcome::ok(body, format!("{} skills", skills.len())))
    }

    fn skill_view(&self, value: &Value) -> Result<ToolOutcome> {
        let name = arg_str(value, "name")?;
        match self.skills.record_use(&name)? {
            Some(skill) => {
                let assets = if skill.assets.is_empty() {
                    String::new()
                } else {
                    format!("\n\nAssets: {}", skill.assets.join(", "))
                };
                Ok(ToolOutcome::ok(
                    format!("{}{assets}", skill.body),
                    format!(
                        "skill {} v{} · {} uses",
                        skill.name, skill.version, skill.uses
                    ),
                ))
            }
            None => Ok(ToolOutcome::err(
                format!("skill {name:?} not found"),
                "skill not found",
            )),
        }
    }

    fn skill_search(&self, value: &Value) -> Result<ToolOutcome> {
        let query = value
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let limit = value
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(8)
            .clamp(1, 20) as usize;
        let skills = self.skills.search(query, limit)?;
        let body = if skills.is_empty() {
            format!("no skills matched {query:?}")
        } else {
            skills
                .iter()
                .map(|skill| {
                    format!(
                        "{} v{} — {}{}",
                        skill.name,
                        skill.version,
                        skill.description,
                        if skill.tags.is_empty() {
                            String::new()
                        } else {
                            format!(" [{}]", skill.tags.join(", "))
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        Ok(ToolOutcome::ok(
            body,
            format!("skill search {query:?} · {} hits", skills.len()),
        ))
    }

    fn skill_history(&self, value: &Value) -> Result<ToolOutcome> {
        let name = arg_str(value, "name")?;
        let history = self.skills.history(&name)?;
        Ok(ToolOutcome::ok(
            serde_json::to_string_pretty(&history)?,
            format!("skill {name} · {} versions", history.len()),
        ))
    }

    async fn skill_rollback(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        let name = arg_str(value, "name")?;
        let version = value
            .get("version")
            .and_then(Value::as_u64)
            .ok_or_else(|| anyhow!("missing version"))? as u32;
        if !self
            .approvals
            .ask(
                agent,
                "skill_rollback",
                &format!("{name} -> v{version}"),
                "Restore an earlier skill version",
            )
            .await?
        {
            return Ok(ToolOutcome::err(
                "denied by approval policy",
                "skill rollback: denied",
            ));
        }
        let skill = self.skills.rollback(&name, version)?;
        Ok(ToolOutcome::ok(
            serde_json::to_string_pretty(&skill)?,
            format!("skill {} rolled back as v{}", skill.name, skill.version),
        ))
    }

    fn skill_validate(&self, value: &Value) -> Result<ToolOutcome> {
        let name = arg_str(value, "name")?;
        let report = self.skills.validate(&name)?;
        Ok(ToolOutcome::ok(
            serde_json::to_string_pretty(&report)?,
            if report.valid {
                format!("skill {} valid", report.name)
            } else {
                format!("skill {} invalid", report.name)
            },
        ))
    }

    fn skill_asset(&self, value: &Value) -> Result<ToolOutcome> {
        let name = arg_str(value, "name")?;
        let path = arg_str(value, "path")?;
        match self.skills.asset(&name, &path)? {
            Some(content) => Ok(ToolOutcome::ok(
                content,
                format!("skill asset {name}/{path}"),
            )),
            None => Ok(ToolOutcome::err(
                format!("asset {path:?} not found in skill {name:?}"),
                "skill asset not found",
            )),
        }
    }

    fn cron_add(&self, value: &Value) -> Result<ToolOutcome> {
        let schedule = arg_str(value, "schedule")?;
        let prompt = arg_str(value, "prompt")?;
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Scheduled task");
        let job = self.cron.add(name, &schedule, &prompt)?;
        Ok(ToolOutcome::ok(
            format!(
                "created cron job {} ({}) schedule {schedule}",
                job.id, job.name
            ),
            format!("cron {} · {}", job.id, schedule),
        ))
    }

    fn cron_list(&self) -> Result<ToolOutcome> {
        let jobs = self.cron.list()?;
        let body = if jobs.is_empty() {
            "no cron jobs".to_string()
        } else {
            jobs.iter()
                .map(|job| {
                    format!(
                        "{} · {} · {} · {}{}",
                        job.id,
                        job.name,
                        job.schedule,
                        if job.enabled { "enabled" } else { "paused" },
                        job.last_run
                            .map(|v| format!(" · last {v}"))
                            .unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        Ok(ToolOutcome::ok(body, format!("{} cron jobs", jobs.len())))
    }

    fn cron_remove(&self, value: &Value) -> Result<ToolOutcome> {
        let id = arg_str(value, "id")?;
        if self.cron.remove(&id)? {
            Ok(ToolOutcome::ok(
                format!("removed cron job {id}"),
                format!("cron {id} removed"),
            ))
        } else {
            Ok(ToolOutcome::err(
                format!("cron job {id:?} not found"),
                "cron not found",
            ))
        }
    }

    fn todo_write(&self, value: &Value) -> Result<ToolOutcome> {
        let items = value
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let path = self.cwd.join(".exelyn-todo.json");
        std::fs::write(&path, serde_json::to_vec_pretty(&items)?)?;
        Ok(ToolOutcome::ok(
            format!("wrote {} todo items to {}", items.len(), path.display()),
            format!("todo · {} items", items.len()),
        ))
    }

    fn resolve(&self, path: &str) -> PathBuf {
        let path = Path::new(path);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.cwd.join(path)
        }
    }
}

fn arg_str(value: &Value, key: &str) -> Result<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| anyhow!("missing string argument {key:?}"))
}

fn string_array(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn is_ignored(path: &Path) -> bool {
    path.file_name()
        .and_then(|v| v.to_str())
        .map(|name| {
            matches!(
                name,
                ".git"
                    | "node_modules"
                    | "target"
                    | "dist"
                    | ".venv"
                    | "__pycache__"
                    | ".pytest_cache"
            )
        })
        .unwrap_or(false)
}

fn truncate(text: &str) -> String {
    if text.chars().count() <= MAX_OUTPUT {
        text.to_string()
    } else {
        format!(
            "{}\n\n… output truncated ({} chars)",
            text.chars().take(MAX_OUTPUT).collect::<String>(),
            text.chars().count()
        )
    }
}

fn first_line(text: &str, max: usize) -> String {
    let line = text.lines().next().unwrap_or(text);
    if line.chars().count() <= max {
        line.to_string()
    } else {
        format!("{}…", line.chars().take(max).collect::<String>())
    }
}

fn strip_html(html: &str) -> String {
    let tags = Regex::new(r"(?is)<script.*?</script>|<style.*?</style>|<[^>]+>").expect("regex");
    let text = tags.replace_all(html, " ");
    let text = text
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ");
    Regex::new(r"\s+")
        .expect("regex")
        .replace_all(&text, " ")
        .trim()
        .to_string()
}

fn decode_ddg_url(raw: &str) -> String {
    if let Some(query) = raw.split("uddg=").nth(1) {
        let encoded = query.split('&').next().unwrap_or(query);
        return urlencoding::decode(encoded)
            .map(|v| v.into_owned())
            .unwrap_or_else(|_| raw.to_string());
    }
    if raw.starts_with("//") {
        format!("https:{raw}")
    } else {
        raw.to_string()
    }
}

pub fn tool_definitions() -> Vec<Value> {
    vec![
        tool(
            "bash",
            "Run a shell command in the workspace. Use for builds, tests, git and inspection.",
            json!({
                "type":"object","properties":{"command":{"type":"string"},"timeout_secs":{"type":"integer","default":120}},"required":["command"]
            }),
        ),
        tool(
            "read_file",
            "Read a text file, optionally a line range.",
            json!({
                "type":"object","properties":{"path":{"type":"string"},"start_line":{"type":"integer"},"end_line":{"type":"integer"}},"required":["path"]
            }),
        ),
        tool(
            "write_file",
            "Create or overwrite a text file.",
            json!({
                "type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"]
            }),
        ),
        tool(
            "edit_file",
            "Replace one exact string in a file.",
            json!({
                "type":"object","properties":{"path":{"type":"string"},"old":{"type":"string"},"new":{"type":"string"}},"required":["path","old","new"]
            }),
        ),
        tool(
            "list_dir",
            "List a directory.",
            json!({
                "type":"object","properties":{"path":{"type":"string","default":"."}}
            }),
        ),
        tool(
            "search_files",
            "Regex search file contents in the workspace.",
            json!({
                "type":"object","properties":{"pattern":{"type":"string"},"path":{"type":"string","default":"."},"max_results":{"type":"integer","default":80}},"required":["pattern"]
            }),
        ),
        tool(
            "web_search",
            "Search the web and return titles, URLs and snippets.",
            json!({
                "type":"object","properties":{"query":{"type":"string"},"max_results":{"type":"integer","default":5}},"required":["query"]
            }),
        ),
        tool(
            "web_fetch",
            "Fetch a URL and return readable text.",
            json!({
                "type":"object","properties":{"url":{"type":"string"}},"required":["url"]
            }),
        ),
        tool(
            "memory_add",
            "Persist a durable fact in ~/.exelyn memory (scope=user for the user profile).",
            json!({
                "type":"object",
                "properties":{
                    "note":{"type":"string"},
                    "scope":{"type":"string","enum":["memory","user"]}
                },
                "required":["note"]
            }),
        ),
        tool(
            "memory_search",
            "Search persistent memory.",
            json!({
                "type":"object","properties":{"query":{"type":"string"}},"required":["query"]
            }),
        ),
        tool(
            "skill_list",
            "List installed skills.",
            json!({"type":"object","properties":{}}),
        ),
        tool(
            "skill_view",
            "Read a skill by name.",
            json!({
                "type":"object","properties":{"name":{"type":"string"}},"required":["name"]
            }),
        ),
        tool(
            "skill_create",
            "Create or update a versioned skill after a task reveals a repeatable procedure. Updating a skill records the previous version.",
            json!({
                "type":"object",
                "properties":{
                    "name":{"type":"string","description":"Short skill name, for example deploy-rust"},
                    "description":{"type":"string","description":"One-line description shown in the skill index"},
                    "body":{"type":"string","description":"The procedure, checklist or examples"},
                    "tags":{"type":"array","items":{"type":"string"},"description":"Searchable tags"},
                    "triggers":{"type":"array","items":{"type":"string"},"description":"Phrases that should trigger this skill"},
                    "assets":{"type":"object","additionalProperties":{"type":"string"},"description":"Optional relative text assets stored with the skill"},
                    "confidence":{"type":"number","description":"Optional 0..1 confidence"}
                },
                "required":["name","body"]
            }),
        ),
        tool(
            "skill_search",
            "Rank installed skills by name, description, tags, triggers or body.",
            json!({
                "type":"object",
                "properties":{"query":{"type":"string"},"limit":{"type":"integer","default":8}},
                "required":["query"]
            }),
        ),
        tool(
            "skill_history",
            "List a skill's versions, newest first.",
            json!({
                "type":"object","properties":{"name":{"type":"string"}},"required":["name"]
            }),
        ),
        tool(
            "skill_rollback",
            "Restore an earlier skill version as a new version. Requires approval.",
            json!({
                "type":"object",
                "properties":{"name":{"type":"string"},"version":{"type":"integer"}},
                "required":["name","version"]
            }),
        ),
        tool(
            "skill_validate",
            "Validate a skill's metadata, body size and safety constraints.",
            json!({
                "type":"object","properties":{"name":{"type":"string"}},"required":["name"]
            }),
        ),
        tool(
            "skill_asset",
            "Read a text asset bundled with a skill.",
            json!({
                "type":"object",
                "properties":{"name":{"type":"string"},"path":{"type":"string"}},
                "required":["name","path"]
            }),
        ),
        tool(
            "cron_add",
            "Schedule a recurring agent prompt.",
            json!({
                "type":"object","properties":{"name":{"type":"string"},"schedule":{"type":"string"},"prompt":{"type":"string"}},"required":["schedule","prompt"]
            }),
        ),
        tool(
            "cron_list",
            "List scheduled jobs.",
            json!({"type":"object","properties":{}}),
        ),
        tool(
            "cron_remove",
            "Remove a scheduled job.",
            json!({
                "type":"object","properties":{"id":{"type":"string"}},"required":["id"]
            }),
        ),
        tool(
            "todo_write",
            "Write the current task plan to .exelyn-todo.json.",
            json!({
                "type":"object","properties":{"items":{"type":"array","items":{"type":"object"}}},"required":["items"]
            }),
        ),
        tool(
            "memory_stats",
            "Show persistent-memory file, entry and byte counts.",
            json!({"type":"object","properties":{}}),
        ),
        tool(
            "checkpoint_create",
            "Snapshot the workspace so later changes can be rolled back.",
            json!({"type":"object","properties":{"label":{"type":"string"}}}),
        ),
        tool(
            "checkpoint_list",
            "List workspace checkpoints.",
            json!({"type":"object","properties":{}}),
        ),
        tool(
            "checkpoint_restore",
            "Restore the workspace from a checkpoint, optionally deleting files created after it.",
            json!({"type":"object","properties":{"id":{"type":"string"},"purge":{"type":"boolean","default":false}},"required":["id"]}),
        ),
        tool(
            "delegate",
            "Run independent sub-agents in parallel and collect their reports.",
            json!({
                "type":"object","properties":{"tasks":{"type":"array","items":{"type":"object","properties":{"role":{"type":"string"},"task":{"type":"string"}},"required":["task"]}}},"required":["tasks"]
            }),
        ),
    ]
}

fn tool(name: &str, description: &str, parameters: Value) -> Value {
    json!({
        "type":"function",
        "function":{"name":name,"description":description,"parameters":parameters}
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ApprovalMode;
    use tokio::sync::mpsc;

    fn toolbox(root: PathBuf) -> Toolbox {
        let checkpoints = crate::checkpoints::CheckpointStore::new(root.join("checkpoints"));
        let (tx, _rx) = mpsc::unbounded_channel();
        let approvals = Arc::new(ApprovalCenter::new(ApprovalMode::Off, tx));
        Toolbox::new(
            root.clone(),
            MemoryStore::new(&root),
            SkillStore::new(&root),
            CronStore::new(&root),
            SessionStore::new(&root),
            approvals,
        )
        .with_checkpoints(checkpoints)
    }

    #[tokio::test]
    async fn write_read_edit_and_search() {
        let root = std::env::temp_dir().join(format!("exelyn-tools-test-{}", uuid::Uuid::new_v4()));
        let tools = toolbox(root.clone());
        let (tx, _rx) = mpsc::unbounded_channel();
        let outcome = tools
            .execute(
                "test",
                "write_file",
                r#"{"path":"a.txt","content":"hello world"}"#,
                &tx,
            )
            .await;
        assert!(outcome.ok, "{}", outcome.content);
        let read = tools
            .execute("test", "read_file", r#"{"path":"a.txt"}"#, &tx)
            .await;
        assert!(read.content.contains("hello world"));
        let edit = tools
            .execute(
                "test",
                "edit_file",
                r#"{"path":"a.txt","old":"world","new":"exelyn"}"#,
                &tx,
            )
            .await;
        assert!(edit.ok, "{}", edit.content);
        let search = tools
            .execute("test", "search_files", r#"{"pattern":"exelyn"}"#, &tx)
            .await;
        assert!(search.content.contains("a.txt"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn checkpoint_tools_restore_a_workspace() {
        let root = std::env::temp_dir().join(format!("exelyn-tools-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("keep.txt"), "original").unwrap();
        let tools = toolbox(root.clone());
        let (tx, _rx) = mpsc::unbounded_channel();
        let created = tools
            .execute("test", "checkpoint_create", r#"{"label":"before"}"#, &tx)
            .await;
        assert!(created.ok, "{}", created.content);
        let id: Value = serde_json::from_str(&created.content).unwrap();
        let id = id.get("id").and_then(Value::as_str).unwrap().to_string();
        std::fs::write(root.join("keep.txt"), "changed").unwrap();
        let restored = tools
            .execute(
                "test",
                "checkpoint_restore",
                &format!(r#"{{"id":"{id}"}}"#),
                &tx,
            )
            .await;
        assert!(restored.ok, "{}", restored.content);
        assert_eq!(
            std::fs::read_to_string(root.join("keep.txt")).unwrap(),
            "original"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn skill_create_is_exposed_to_the_model() {
        for expected in [
            "skill_create",
            "skill_search",
            "skill_history",
            "skill_rollback",
            "skill_validate",
            "skill_asset",
        ] {
            assert!(tool_definitions().iter().any(|tool| {
                tool.get("function")
                    .and_then(|function| function.get("name"))
                    .and_then(Value::as_str)
                    == Some(expected)
            }));
        }
    }

    #[tokio::test]
    async fn recalls_sessions_and_creates_skills() {
        let root = std::env::temp_dir().join(format!("exelyn-tools-test-{}", uuid::Uuid::new_v4()));
        let tools = toolbox(root.clone());
        let (tx, _rx) = mpsc::unbounded_channel();
        let mut session = tools.sessions.create("recall test").unwrap();
        session
            .messages
            .push(crate::types::Message::user("the magic word is xylophone"));
        tools.sessions.save(&mut session).unwrap();

        let hit = tools
            .execute("test", "session_search", r#"{"query":"xylophone"}"#, &tx)
            .await;
        assert!(
            hit.ok && hit.content.contains("xylophone"),
            "{}",
            hit.content
        );

        let skill = tools
            .execute(
                "test",
                "skill_create",
                r#"{"name":"deploy","description":"Deploy safely","body":"1. Run tests\n2. Ship"}"#,
                &tx,
            )
            .await;
        assert!(skill.ok, "{}", skill.content);
        assert!(root.join("skills/deploy/SKILL.md").exists());
        let search = tools
            .execute("test", "skill_search", r#"{"query":"deploy"}"#, &tx)
            .await;
        assert!(
            search.ok && search.content.contains("deploy"),
            "{}",
            search.content
        );
        let history = tools
            .execute("test", "skill_history", r#"{"name":"deploy"}"#, &tx)
            .await;
        assert!(
            history.ok && history.content.contains("version"),
            "{}",
            history.content
        );
        let validate = tools
            .execute("test", "skill_validate", r#"{"name":"deploy"}"#, &tx)
            .await;
        assert!(
            validate.ok && validate.content.contains("true"),
            "{}",
            validate.content
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
