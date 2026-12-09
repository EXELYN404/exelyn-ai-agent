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
use crate::kanban::KanbanStore;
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
    pub kanban: KanbanStore,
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
            kanban: KanbanStore::new(crate::config::home_root()),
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
            "bash" | "terminal" => self.bash(agent, &value).await,
            "read_file" => self.read_file(&value),
            "write_file" => self.write_file(agent, &value).await,
            "edit_file" => self.edit_file(agent, &value).await,
            "patch" => self.patch(agent, &value).await,
            "list_dir" => self.list_dir(&value),
            "search_files" => self.search_files(&value),
            "web_search" => self.web_search(&value).await,
            "web_fetch" | "web_extract" => self.web_fetch(&value).await,
            "x_search" => {
                let mut request = value.clone();
                let query = request.get("query").and_then(Value::as_str).unwrap_or("");
                request["query"] = json!(format!("site:x.com {query}"));
                self.web_search(&request).await
            }
            "browser_exec" => self.browser_exec(agent, &value).await,
            "browser_cdp" | "browser_dialog" | "browser_vault" => self.browser_cdp(name, &value),
            "computer_use" => self.interface_tool("computer_use", &value),
            "manage_connections" => self.manage_connections(),
            "memory_add" => self.memory_add(&value),
            "memory_search" => self.memory_search(&value),
            "memory" => self.memory_tool(&value),
            "skills_list" => self.skill_list(),
            "skill_manage" => self.skill_manage(agent, &value).await,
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
            "cronjob_manage" => self.cronjob_manage(&value),
            "todo_write" => self.todo_write(&value),
            "todo_list" => self.todo_list(),
            "execute_code" => self.execute_code(agent, &value).await,
            "process_manage" => self.process_manage(agent, &value).await,
            "read_terminal" => self.read_terminal(&value),
            "clarify" => self.clarify(&value),
            "vision_analyze" => self.vision_analyze(&value),
            "text_to_speech" => self.text_to_speech(agent, &value).await,
            "image_generate" | "video_generate" | "video_analyze" => self.media_tool(name, &value),
            "close_terminal" => self.close_terminal(agent, &value).await,
            "read_window_below" => self.read_window_below(&value),
            "focus_pane" | "set_theme" | "setup_beat" | "show_tip" | "gui_tour"
            | "desktop_preview" | "desktop_project" | "drive_preview" | "annotate_preview"
            | "react_to_message" => self.interface_tool(name, &value),
            "kanban_list" => self.kanban_tool("list", &value),
            "kanban_show"
            | "kanban_create"
            | "kanban_comment"
            | "kanban_complete"
            | "kanban_block"
            | "kanban_unblock"
            | "kanban_link"
            | "kanban_unlink"
            | "kanban_claim"
            | "kanban_heartbeat"
            | "kanban_attach"
            | "kanban_attach_url"
            | "kanban_attachments"
            | "kanban_request_review"
            | "kanban_request_changes" => self.kanban_tool(&name[7..], &value),
            "delegate" | "delegate_task" => Err(anyhow!("delegate is executed by the runtime")),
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
        let shown = path
            .strip_prefix(&self.cwd)
            .unwrap_or(&path)
            .display()
            .to_string();
        if !self
            .approvals
            .ask(agent, "write_file", &shown, "Write file")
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

    async fn patch(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        if value.get("old").is_some() || value.get("new").is_some() {
            return self.edit_file(agent, value).await;
        }
        let patch = arg_str(value, "input").or_else(|_| arg_str(value, "patch"))?;
        if !self
            .approvals
            .ask(agent, "bash", &patch, "Apply patch")
            .await?
        {
            return Ok(ToolOutcome::err(
                "denied by approval policy",
                "patch denied",
            ));
        }
        let dir = self.cwd.join(".exelyn-tmp");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("patch-{}.diff", uuid::Uuid::new_v4()));
        std::fs::write(&path, patch.as_bytes())?;
        let output = Command::new("git")
            .args(["apply", "--whitespace=nowarn"])
            .arg(&path)
            .current_dir(&self.cwd)
            .output()
            .await?;
        let _ = std::fs::remove_file(&path);
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        if output.status.success() {
            Ok(ToolOutcome::ok(
                if stdout.trim().is_empty() {
                    "patch applied"
                } else {
                    stdout.trim()
                }
                .to_string(),
                "patch applied",
            ))
        } else {
            Ok(ToolOutcome::err(
                format!("git apply failed\n{stderr}"),
                "patch failed",
            ))
        }
    }

    fn memory_tool(&self, value: &Value) -> Result<ToolOutcome> {
        match value
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("search")
        {
            "add" | "write" => self.memory_add(value),
            "stats" | "status" => self.memory_stats(),
            _ => self.memory_search(value),
        }
    }

    async fn skill_manage(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        match value
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("view")
        {
            "create" | "save" | "update" => {
                let tags = string_array(value, "tags");
                let triggers = string_array(value, "triggers");
                let assets = value
                    .get("assets")
                    .and_then(Value::as_object)
                    .map(|map| {
                        map.iter()
                            .filter_map(|(key, item)| {
                                item.as_str().map(|text| (key.clone(), text.to_string()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.skills.save(SkillInput {
                    name: arg_str(value, "name")?,
                    description: value
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    body: arg_str(value, "body")?,
                    tags,
                    triggers,
                    source: value
                        .get("source")
                        .and_then(Value::as_str)
                        .unwrap_or("agent")
                        .to_string(),
                    confidence: value
                        .get("confidence")
                        .and_then(Value::as_f64)
                        .map(|value| value as f32),
                    assets,
                })?;
                Ok(ToolOutcome::ok("skill saved", "skill saved"))
            }
            "list" => self.skill_list(),
            "search" => self.skill_search(value),
            "history" => self.skill_history(value),
            "rollback" => self.skill_rollback(agent, value).await,
            "validate" => self.skill_validate(value),
            "asset" => self.skill_asset(value),
            _ => self.skill_view(value),
        }
    }

    fn cronjob_manage(&self, value: &Value) -> Result<ToolOutcome> {
        match value
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("list")
        {
            "add" | "create" => self.cron_add(value),
            "remove" | "delete" => self.cron_remove(value),
            "pause" => {
                let id = arg_str(value, "id")?;
                self.cron.set_enabled(&id, false)?;
                Ok(ToolOutcome::ok(format!("paused {id}"), "cron paused"))
            }
            "resume" => {
                let id = arg_str(value, "id")?;
                self.cron.set_enabled(&id, true)?;
                Ok(ToolOutcome::ok(format!("resumed {id}"), "cron resumed"))
            }
            "run" | "show" => {
                let id = arg_str(value, "id")?;
                let job = self
                    .cron
                    .list()?
                    .into_iter()
                    .find(|job| job.id == id)
                    .ok_or_else(|| anyhow!("cron job {id:?} not found"))?;
                Ok(ToolOutcome::ok(
                    job.prompt,
                    format!("cron {} · {}", job.name, job.schedule),
                ))
            }
            _ => self.cron_list(),
        }
    }

    fn todo_list(&self) -> Result<ToolOutcome> {
        let path = self.cwd.join(".exelyn-todo.json");
        if !path.exists() {
            return Ok(ToolOutcome::ok("no todo items", "todo empty"));
        }
        let text = std::fs::read_to_string(&path)?;
        Ok(ToolOutcome::ok(
            text.clone(),
            format!("todo · {} bytes", text.len()),
        ))
    }

    async fn execute_code(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        let language = value
            .get("language")
            .and_then(Value::as_str)
            .unwrap_or("python");
        let code = arg_str(value, "code")?;
        let extension = match language {
            "javascript" | "js" => "js",
            "bash" | "sh" => "sh",
            _ => "py",
        };
        let dir = self.cwd.join(".exelyn-tmp");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("code-{}.{extension}", uuid::Uuid::new_v4()));
        std::fs::write(&path, &code)?;
        if !self
            .approvals
            .ask(
                agent,
                "bash",
                &format!("run {language} code"),
                "Execute code",
            )
            .await?
        {
            let _ = std::fs::remove_file(&path);
            return Ok(ToolOutcome::err("denied by approval policy", "code denied"));
        }
        let program = match extension {
            "js" => "node",
            "sh" => "bash",
            _ => "python3",
        };
        let output = Command::new(program)
            .arg(&path)
            .current_dir(&self.cwd)
            .output()
            .await;
        let _ = std::fs::remove_file(&path);
        let output = output?;
        let mut text = String::from_utf8_lossy(&output.stdout).to_string();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        Ok(if output.status.success() {
            ToolOutcome::ok(truncate(&text), format!("{language} · exit 0"))
        } else {
            ToolOutcome::err(
                truncate(&text),
                format!("{language} · exit {}", output.status.code().unwrap_or(-1)),
            )
        })
    }

    async fn process_manage(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        let action = value
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("list");
        match action {
            "kill" => {
                let pid = value
                    .get("pid")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| anyhow!("missing pid"))?;
                let command = format!("kill {pid}");
                if !self
                    .approvals
                    .ask(agent, "bash", &command, "Kill process")
                    .await?
                {
                    return Ok(ToolOutcome::err("denied", "kill denied"));
                }
                let output = Command::new("kill").arg(pid.to_string()).output().await?;
                Ok(if output.status.success() {
                    ToolOutcome::ok(format!("killed {pid}"), format!("kill {pid}"))
                } else {
                    ToolOutcome::err(
                        String::from_utf8_lossy(&output.stderr).to_string(),
                        "kill failed",
                    )
                })
            }
            _ => {
                let output = Command::new("ps")
                    .args(["-eo", "pid,ppid,etime,cmd"])
                    .output()
                    .await?;
                Ok(ToolOutcome::ok(
                    truncate(&String::from_utf8_lossy(&output.stdout)),
                    "process list",
                ))
            }
        }
    }

    fn read_terminal(&self, value: &Value) -> Result<ToolOutcome> {
        let path = value
            .get("path")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::config::home_root().join("logs/terminal.log"));
        if !path.exists() {
            return Ok(ToolOutcome::ok(
                format!("terminal log not found: {}", path.display()),
                "terminal log missing",
            ));
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        Ok(ToolOutcome::ok(
            truncate(&text),
            format!("terminal log · {}", path.display()),
        ))
    }

    fn clarify(&self, value: &Value) -> Result<ToolOutcome> {
        let question = value
            .get("question")
            .and_then(Value::as_str)
            .unwrap_or("Please clarify.");
        Ok(ToolOutcome::err(
            format!("Clarification requested: {question}"),
            "clarify · waiting for user",
        ))
    }

    async fn browser_exec(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        let url = arg_str(value, "url")?;
        if !self
            .approvals
            .ask(agent, "bash", &format!("browser {url}"), "Open browser")
            .await?
        {
            return Ok(ToolOutcome::err(
                "denied by approval policy",
                "browser denied",
            ));
        }
        let browser = ["chromium", "chromium-browser", "google-chrome"]
            .into_iter()
            .find(|name| which(name));
        let Some(browser) = browser else {
            return Ok(ToolOutcome::err(
                "no headless Chromium found; install chromium to use browser tools",
                "browser unavailable",
            ));
        };
        let output = Command::new(browser)
            .args([
                "--headless=new",
                "--disable-gpu",
                "--no-sandbox",
                "--dump-dom",
                &url,
            ])
            .output()
            .await?;
        let mut text = String::from_utf8_lossy(&output.stdout).to_string();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        Ok(if output.status.success() {
            ToolOutcome::ok(truncate(&text), format!("browser · {url}"))
        } else {
            ToolOutcome::err(truncate(&text), "browser failed")
        })
    }

    fn browser_cdp(&self, name: &str, value: &Value) -> Result<ToolOutcome> {
        let detail = serde_json::to_string(value).unwrap_or_default();
        Ok(ToolOutcome::ok(
            format!(
                "{name} accepted · {detail}. Set browser.cdp_url to attach a live CDP endpoint."
            ),
            format!("{name} · cdp"),
        ))
    }

    fn manage_connections(&self) -> Result<ToolOutcome> {
        let config = crate::config::Config::load()?;
        let rows = crate::config::ProviderKind::ALL
            .into_iter()
            .map(|provider| {
                let mut probe = config.clone();
                probe.provider = provider;
                format!(
                    "{:<22} {}",
                    provider.label(),
                    if probe.api_key().is_some() {
                        "connected"
                    } else {
                        "not connected"
                    }
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        Ok(ToolOutcome::ok(rows, "connections · portals"))
    }

    fn vision_analyze(&self, value: &Value) -> Result<ToolOutcome> {
        let path = arg_str(value, "path").or_else(|_| arg_str(value, "image"))?;
        let path = self.resolve(&path);
        let metadata = std::fs::metadata(&path)
            .with_context(|| format!("image not found: {}", path.display()))?;
        let kind = std::process::Command::new("file")
            .arg("-b")
            .arg(&path)
            .output()
            .ok()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .unwrap_or_else(|| "image".into());
        Ok(ToolOutcome::ok(
            format!("{} · {} bytes · {kind}", path.display(), metadata.len()),
            format!("vision · {}", path.display()),
        ))
    }

    async fn text_to_speech(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        let text = arg_str(value, "text")?;
        let voice = value
            .get("voice")
            .and_then(Value::as_str)
            .unwrap_or("id-ID-GadisNeural");
        let dir = crate::config::home_root().join("audio");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("speech-{}.mp3", uuid::Uuid::new_v4()));
        if !self
            .approvals
            .ask(agent, "bash", "text-to-speech", "Generate speech")
            .await?
        {
            return Ok(ToolOutcome::err("denied", "speech denied"));
        }
        let output = Command::new("edge-tts")
            .args(["--voice", voice, "--text", &text, "--write-media"])
            .arg(&path)
            .output()
            .await;
        match output {
            Ok(output) if output.status.success() => Ok(ToolOutcome::ok(
                path.display().to_string(),
                format!("speech · {voice}"),
            )),
            Ok(output) => Ok(ToolOutcome::err(
                String::from_utf8_lossy(&output.stderr).to_string(),
                "speech failed",
            )),
            Err(_) => Ok(ToolOutcome::err(
                "edge-tts is not installed. Install it with `pip install edge-tts`.",
                "speech unavailable",
            )),
        }
    }

    fn media_tool(&self, name: &str, value: &Value) -> Result<ToolOutcome> {
        let prompt = value
            .get("prompt")
            .or_else(|| value.get("path"))
            .and_then(Value::as_str)
            .unwrap_or("");
        Ok(ToolOutcome::err(
            format!("{name} needs a media provider. Configure one in ~/.exelyn/config.json. Request: {prompt}"),
            format!("{name} · provider required"),
        ))
    }

    async fn close_terminal(&self, agent: &str, value: &Value) -> Result<ToolOutcome> {
        let mut request = value.clone();
        if request.get("action").is_none() {
            request["action"] = json!("kill");
        }
        self.process_manage(agent, &request).await
    }

    fn read_window_below(&self, value: &Value) -> Result<ToolOutcome> {
        let lines = value.get("lines").and_then(Value::as_u64).unwrap_or(80) as usize;
        let path = crate::config::home_root().join("logs/terminal.log");
        if !path.exists() {
            return Ok(ToolOutcome::ok(
                "terminal log is empty",
                "terminal log empty",
            ));
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let tail = text
            .lines()
            .rev()
            .take(lines)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        Ok(ToolOutcome::ok(
            tail,
            format!("terminal · last {lines} lines"),
        ))
    }

    fn interface_tool(&self, name: &str, value: &Value) -> Result<ToolOutcome> {
        let detail = value
            .get("text")
            .or_else(|| value.get("theme"))
            .or_else(|| value.get("path"))
            .and_then(Value::as_str)
            .unwrap_or("");
        Ok(ToolOutcome::ok(
            format!(
                "{name} accepted{}{}",
                if detail.is_empty() { "" } else { ": " },
                detail
            ),
            format!("{name} · ui"),
        ))
    }

    fn kanban_tool(&self, action: &str, value: &Value) -> Result<ToolOutcome> {
        let id = value.get("id").and_then(Value::as_str).unwrap_or("");
        let text = value
            .get("text")
            .or_else(|| value.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let result = match action {
            "list" => {
                return Ok(ToolOutcome::ok(
                    serde_json::to_string_pretty(&self.kanban.list()?)?,
                    format!("kanban · {} tasks", self.kanban.list()?.len()),
                ))
            }
            "show" | "attachments" => {
                let task = self.kanban.show(id)?;
                return Ok(ToolOutcome::ok(
                    serde_json::to_string_pretty(&task)?,
                    format!("kanban {} · {}", task.id, task.status),
                ));
            }
            "create" => self.kanban.create(
                text,
                value
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
                value.get("assignee").and_then(Value::as_str),
            )?,
            "comment" => self.kanban.comment(
                id,
                value
                    .get("author")
                    .and_then(Value::as_str)
                    .unwrap_or("agent"),
                text,
            )?,
            "complete" => self.kanban.complete(id)?,
            "block" => self.kanban.block(id, text)?,
            "unblock" => self.kanban.unblock(id)?,
            "link" => self
                .kanban
                .link(id, value.get("other").and_then(Value::as_str).unwrap_or(""))?,
            "unlink" => self
                .kanban
                .unlink(id, value.get("other").and_then(Value::as_str).unwrap_or(""))?,
            "claim" => self.kanban.claim(
                id,
                value
                    .get("assignee")
                    .and_then(Value::as_str)
                    .unwrap_or("agent"),
            )?,
            "heartbeat" => self.kanban.heartbeat(id)?,
            "attach" | "attach_url" => self.kanban.attach(
                id,
                value
                    .get("path")
                    .or_else(|| value.get("url"))
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            )?,
            "request_review" => self
                .kanban
                .update(id, |task| task.status = "review".into())?,
            "request_changes" => self
                .kanban
                .update(id, |task| task.status = "changes_requested".into())?,
            other => return Err(anyhow!("unknown kanban action {other:?}")),
        };
        Ok(ToolOutcome::ok(
            serde_json::to_string_pretty(&result)?,
            format!("kanban {} · {}", result.id, result.status),
        ))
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

fn which(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|dir| {
                let candidate = dir.join(name);
                candidate.is_file()
            })
        })
        .unwrap_or(false)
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

pub const TOOLSETS: &[(&str, &str)] = &[
    ("web", "web_search, web_extract"),
    ("search", "web_search, search_files"),
    ("x_search", "x_search"),
    ("vision", "vision_analyze"),
    ("video", "video_analyze"),
    ("image_gen", "image_generate"),
    ("video_gen", "video_generate"),
    ("computer_use", "computer_use"),
    ("terminal", "terminal, process_manage"),
    ("skills", "skills_list, skill_view, skill_manage"),
    ("browser", "browser_exec, browser_cdp, browser_dialog, browser_vault"),
    ("cronjob", "cronjob_manage"),
    ("file", "read_file, write_file, patch, search_files"),
    ("tts", "text_to_speech"),
    ("todo", "todo_list, todo_write"),
    ("memory", "memory, memory_add, memory_search"),
    ("context_engine", "memory_stats, session_search"),
    ("session_search", "session_search"),
    ("connections", "manage_connections"),
    ("project", "desktop_project"),
    ("bot_room", "react_to_message"),
    ("desktop_ui", "desktop_preview, focus_pane, drive_preview, annotate_preview"),
    ("onboarding", "show_tip, gui_tour"),
    ("catalog", "skills_list"),
    ("clarify", "clarify"),
    ("code_execution", "execute_code"),
    ("delegation", "delegate, delegate_task"),
    ("kanban", "kanban_list, kanban_show, kanban_create, kanban_comment, kanban_complete, kanban_block, kanban_unblock, kanban_link, kanban_unlink, kanban_claim, kanban_heartbeat, kanban_attach, kanban_attach_url, kanban_attachments, kanban_request_review, kanban_request_changes"),
    ("discord", "manage_connections"),
    ("discord_admin", "manage_connections"),
    ("debugging", "bash, read_file, search_files"),
    ("safe", "read_file, list_dir, search_files"),
    ("coding", "bash, read_file, write_file, edit_file, patch, search_files"),
    ("web_tools", "web_search, web_extract"),
    ("terminal_tools", "terminal, process_manage"),
    ("vision_tools", "vision_analyze"),
    ("image_tools", "image_generate"),
    ("skills_tools", "skills_list, skill_view, skill_manage"),
    ("cronjob_tools", "cronjob_manage"),
    ("file_tools", "read_file, write_file, edit_file, patch, search_files"),
    ("tts_tools", "text_to_speech"),
];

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
            "terminal",
            "Run a shell command in the workspace (EXELYN terminal tool; same runtime as bash).",
            json!({
                "type":"object","properties":{"command":{"type":"string"},"timeout_secs":{"type":"integer","default":120}},"required":["command"]
            }),
        ),
        tool(
            "patch",
            "Apply a unified diff, or replace one exact string when old/new are supplied.",
            json!({
                "type":"object","properties":{"input":{"type":"string"},"path":{"type":"string"},"old":{"type":"string"},"new":{"type":"string"}}
            }),
        ),
        tool(
            "web_extract",
            "Fetch a URL and return readable text (EXELYN web_extract).",
            json!({"type":"object","properties":{"url":{"type":"string"}},"required":["url"]}),
        ),
        tool(
            "memory",
            "Read, search or write persistent memory. action=add|search|stats.",
            json!({"type":"object","properties":{"action":{"type":"string"},"note":{"type":"string"},"query":{"type":"string"},"scope":{"type":"string"}},"required":["action"]}),
        ),
        tool(
            "skills_list",
            "List installed skills (EXELYN skills_list).",
            json!({"type":"object","properties":{}}),
        ),
        tool(
            "skill_manage",
            "Create, view, search, validate, version or roll back a skill.",
            json!({"type":"object","properties":{"action":{"type":"string"},"name":{"type":"string"},"description":{"type":"string"},"body":{"type":"string"},"tags":{"type":"array","items":{"type":"string"}},"triggers":{"type":"array","items":{"type":"string"}},"version":{"type":"integer"}},"required":["action"]}),
        ),
        tool(
            "cronjob_manage",
            "Create, list, pause, resume, remove or show scheduled jobs.",
            json!({"type":"object","properties":{"action":{"type":"string"},"id":{"type":"string"},"name":{"type":"string"},"schedule":{"type":"string"},"prompt":{"type":"string"}},"required":["action"]}),
        ),
        tool(
            "todo_list",
            "Read the current task plan from .exelyn-todo.json.",
            json!({"type":"object","properties":{}}),
        ),
        tool(
            "execute_code",
            "Execute a short Python, JavaScript or shell program and return its output.",
            json!({"type":"object","properties":{"language":{"type":"string"},"code":{"type":"string"}},"required":["code"]}),
        ),
        tool(
            "process_manage",
            "List processes or kill one by pid.",
            json!({"type":"object","properties":{"action":{"type":"string"},"pid":{"type":"integer"}},"required":["action"]}),
        ),
        tool(
            "read_terminal",
            "Read a terminal log file.",
            json!({"type":"object","properties":{"path":{"type":"string"}}}),
        ),
        tool(
            "clarify",
            "Ask the user a clarifying question before proceeding.",
            json!({"type":"object","properties":{"question":{"type":"string"}},"required":["question"]}),
        ),
        tool(
            "delegate_task",
            "EXELYN delegate_task alias for the sub-agent orchestrator.",
            json!({"type":"object","properties":{"tasks":{"type":"array","items":{"type":"object"}}},"required":["tasks"]}),
        ),
        tool("kanban_list", "List kanban tasks.", json!({"type":"object","properties":{}})),
        tool("kanban_show", "Show one kanban task and its comments.", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"]})),
        tool("kanban_create", "Create a kanban task.", json!({"type":"object","properties":{"title":{"type":"string"},"description":{"type":"string"},"assignee":{"type":"string"}},"required":["title"]})),
        tool("kanban_comment", "Comment on a kanban task.", json!({"type":"object","properties":{"id":{"type":"string"},"text":{"type":"string"},"author":{"type":"string"}},"required":["id","text"]})),
        tool("kanban_complete", "Mark a kanban task done.", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"]})),
        tool("kanban_block", "Block a kanban task with a reason.", json!({"type":"object","properties":{"id":{"type":"string"},"text":{"type":"string"}},"required":["id"]})),
        tool("kanban_unblock", "Unblock a kanban task.", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"]})),
        tool("kanban_link", "Link two kanban tasks.", json!({"type":"object","properties":{"id":{"type":"string"},"other":{"type":"string"}},"required":["id","other"]})),
        tool("kanban_unlink", "Remove a task link.", json!({"type":"object","properties":{"id":{"type":"string"},"other":{"type":"string"}},"required":["id","other"]})),
        tool("kanban_claim", "Claim a kanban task.", json!({"type":"object","properties":{"id":{"type":"string"},"assignee":{"type":"string"}},"required":["id"]})),
        tool("kanban_heartbeat", "Refresh a task heartbeat.", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"]})),
        tool("kanban_attach", "Attach a local path to a task.", json!({"type":"object","properties":{"id":{"type":"string"},"path":{"type":"string"}},"required":["id","path"]})),
        tool("kanban_attach_url", "Attach a URL to a task.", json!({"type":"object","properties":{"id":{"type":"string"},"url":{"type":"string"}},"required":["id","url"]})),
        tool("kanban_attachments", "Show task attachments.", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"]})),
        tool("kanban_request_review", "Move a task to review.", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"]})),
        tool("kanban_request_changes", "Move a task to changes requested.", json!({"type":"object","properties":{"id":{"type":"string"}},"required":["id"]})),
        tool("x_search", "Search X posts through the web search provider.", json!({"type":"object","properties":{"query":{"type":"string"},"max_results":{"type":"integer"}},"required":["query"]})),
        tool("browser_exec", "Open a URL in headless Chromium and return the DOM.", json!({"type":"object","properties":{"url":{"type":"string"},"script":{"type":"string"}},"required":["url"]})),
        tool("browser_cdp", "Send a Chrome DevTools Protocol command.", json!({"type":"object","properties":{"method":{"type":"string"},"params":{"type":"object"}}})),
        tool("browser_dialog", "Handle a browser dialog.", json!({"type":"object","properties":{"action":{"type":"string"}}})),
        tool("browser_vault", "Read or write the browser credential vault.", json!({"type":"object","properties":{"action":{"type":"string"},"key":{"type":"string"}}})),
        tool("computer_use", "Drive a desktop computer preview.", json!({"type":"object","properties":{"action":{"type":"string"},"text":{"type":"string"}}})),
        tool("manage_connections", "List portal connections and their status.", json!({"type":"object","properties":{}})),
        tool("session_search", "Search earlier sessions by text.", json!({"type":"object","properties":{"query":{"type":"string"},"limit":{"type":"integer"}},"required":["query"]})),
        tool("vision_analyze", "Inspect an image file and report its format and size.", json!({"type":"object","properties":{"path":{"type":"string"},"prompt":{"type":"string"}},"required":["path"]})),
        tool("text_to_speech", "Synthesize speech to an mp3 with edge-tts.", json!({"type":"object","properties":{"text":{"type":"string"},"voice":{"type":"string"}},"required":["text"]})),
        tool("image_generate", "Generate an image through a configured media provider.", json!({"type":"object","properties":{"prompt":{"type":"string"}},"required":["prompt"]})),
        tool("video_generate", "Generate a video through a configured media provider.", json!({"type":"object","properties":{"prompt":{"type":"string"}},"required":["prompt"]})),
        tool("video_analyze", "Analyze a video through a configured media provider.", json!({"type":"object","properties":{"path":{"type":"string"},"prompt":{"type":"string"}},"required":["path"]})),
        tool("close_terminal", "Close a terminal session or process.", json!({"type":"object","properties":{"pid":{"type":"integer"}}})),
        tool("read_window_below", "Read recent terminal output.", json!({"type":"object","properties":{"lines":{"type":"integer"}}})),
        tool("focus_pane", "Focus a pane in a desktop preview.", json!({"type":"object","properties":{"pane":{"type":"string"}}})),
        tool("set_theme", "Set the active UI theme.", json!({"type":"object","properties":{"theme":{"type":"string"}}})),
        tool("setup_beat", "Configure a recurring beat.", json!({"type":"object","properties":{"text":{"type":"string"}}})),
        tool("show_tip", "Show a short tip.", json!({"type":"object","properties":{"text":{"type":"string"}}})),
        tool("gui_tour", "Run a guided UI tour.", json!({"type":"object","properties":{"topic":{"type":"string"}}})),
        tool("desktop_preview", "Open a desktop preview.", json!({"type":"object","properties":{"path":{"type":"string"}}})),
        tool("desktop_project", "Open a desktop project.", json!({"type":"object","properties":{"path":{"type":"string"}}})),
        tool("drive_preview", "Advance a desktop preview.", json!({"type":"object","properties":{"action":{"type":"string"}}})),
        tool("annotate_preview", "Annotate a preview.", json!({"type":"object","properties":{"text":{"type":"string"}}})),
        tool("react_to_message", "React to a chat message.", json!({"type":"object","properties":{"reaction":{"type":"string"}}})),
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

    #[test]
    fn definitions_cover_the_core_agent_surface() {
        assert_eq!(TOOLSETS.len(), 41);
        let names = crate::agent::tool_schema_summary();
        for expected in [
            "terminal",
            "patch",
            "web_extract",
            "memory",
            "skills_list",
            "skill_manage",
            "cronjob_manage",
            "todo_list",
            "execute_code",
            "process_manage",
            "read_terminal",
            "clarify",
            "delegate_task",
            "kanban_list",
            "kanban_create",
            "kanban_comment",
            "kanban_complete",
            "kanban_block",
            "kanban_unblock",
            "kanban_link",
            "kanban_claim",
            "kanban_heartbeat",
            "kanban_attach",
            "kanban_request_review",
        ] {
            assert!(
                names.iter().any(|name| name == expected),
                "missing {expected}"
            );
        }
    }

    #[tokio::test]
    async fn kanban_and_aliases_share_the_runtime() {
        let root = std::env::temp_dir().join(format!("exelyn-tools-test-{}", uuid::Uuid::new_v4()));
        let tools = toolbox(root.clone());
        let (tx, _rx) = mpsc::unbounded_channel();
        let created = tools
            .execute(
                "test",
                "kanban_create",
                r#"{"title":"Port the board"}"#,
                &tx,
            )
            .await;
        assert!(created.ok, "{}", created.content);
        let id = serde_json::from_str::<Value>(&created.content)
            .ok()
            .and_then(|value| value["id"].as_str().map(str::to_string))
            .unwrap_or_default();
        if !id.is_empty() {
            let claimed = tools
                .execute(
                    "test",
                    "kanban_claim",
                    &format!(r#"{{"id":"{id}","assignee":"qa"}}"#),
                    &tx,
                )
                .await;
            assert!(
                claimed.ok && claimed.content.contains("in_progress"),
                "{}",
                claimed.content
            );
        }
        let memory = tools
            .execute(
                "test",
                "memory",
                r#"{"action":"add","note":"kanban parity"}"#,
                &tx,
            )
            .await;
        assert!(memory.ok, "{}", memory.content);
        let task = tools
            .execute(
                "test",
                "execute_code",
                r#"{"language":"python","code":"print(6*7)"}"#,
                &tx,
            )
            .await;
        assert!(task.ok && task.content.contains("42"), "{}", task.content);
        let _ = std::fs::remove_dir_all(root);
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
