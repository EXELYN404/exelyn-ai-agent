use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use reqwest::multipart;
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::agent::Runtime;
use crate::config::{ApprovalMode, Config};
use crate::daemon::living::ProactiveBudget;
use crate::types::AgentEvent;

pub async fn run(
    runtime: Arc<Runtime>,
    mut events: mpsc::UnboundedReceiver<AgentEvent>,
) -> Result<()> {
    let config = runtime.config().await;
    let token = telegram_token(&config)?;
    let allowed = allowed_users(&config);
    if allowed.is_empty() {
        anyhow::bail!(
            "Telegram allowlist is empty. Set TELEGRAM_ALLOWED_USERS=123456789 (comma-separated) or add allowed_users to ~/.exelyn/config.toml"
        );
    }
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(70))
        .build()?;
    let base = format!("https://api.telegram.org/bot{token}");
    let me: Value = http
        .get(format!("{base}/getMe"))
        .send()
        .await?
        .json()
        .await
        .context("Telegram getMe")?;
    if me.get("ok") != Some(&json!(true)) {
        anyhow::bail!("Telegram rejected the bot token: {}", me);
    }
    let username = me
        .get("result")
        .and_then(|v| v.get("username"))
        .and_then(Value::as_str)
        .unwrap_or("bot");
    let _ = http.post(format!("{base}/deleteWebhook")).send().await;
    println!("Telegram gateway connected as @{username}");
    println!(
        "Allowed users: {}",
        allowed.iter().cloned().collect::<Vec<_>>().join(", ")
    );

    let mut gateway = Gateway {
        http,
        base,
        allowed,
        runtime,
        offset: 0,
        sessions: HashMap::new(),
        busy: HashSet::new(),
        drafts: HashMap::new(),
        pending: HashMap::new(),
        downloads: crate::config::home_root().join("downloads"),
    };

    loop {
        tokio::select! {
            maybe = events.recv() => {
                match maybe {
                    Some(event) => gateway.handle_event(event).await,
                    None => break,
                }
            }
            result = gateway.get_updates() => {
                match result {
                    Ok(updates) => {
                        for update in updates {
                            if let Err(error) = gateway.handle_update(update).await {
                                eprintln!("telegram update error: {error:#}");
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("telegram polling error: {error:#}");
                        tokio::time::sleep(Duration::from_secs(3)).await;
                    }
                }
            }
        }
    }
    Ok(())
}

fn telegram_token(config: &Config) -> Result<String> {
    if let Ok(value) = std::env::var("TELEGRAM_BOT_TOKEN") {
        if !value.trim().is_empty() {
            return Ok(value.trim().to_string());
        }
    }
    if !config.telegram.bot_token.trim().is_empty() {
        return Ok(config.telegram.bot_token.trim().to_string());
    }
    anyhow::bail!("Telegram bot token is missing. Set TELEGRAM_BOT_TOKEN or telegram.bot_token in ~/.exelyn/config.toml")
}

fn allowed_users(config: &Config) -> HashSet<String> {
    let mut allowed: HashSet<String> = config
        .telegram
        .allowed_users
        .iter()
        .map(|v| v.trim().to_string())
        .collect();
    if let Ok(value) = std::env::var("TELEGRAM_ALLOWED_USERS") {
        for item in value.split(',') {
            let item = item.trim();
            if !item.is_empty() {
                allowed.insert(item.to_string());
            }
        }
    }
    allowed.retain(|v| !v.is_empty());
    allowed
}

struct Gateway {
    http: reqwest::Client,
    base: String,
    allowed: HashSet<String>,
    runtime: Arc<Runtime>,
    offset: i64,
    sessions: HashMap<i64, String>,
    busy: HashSet<i64>,
    drafts: HashMap<String, String>,
    pending: HashMap<String, i64>,
    downloads: PathBuf,
}

impl Gateway {
    async fn get_updates(&mut self) -> Result<Vec<Value>> {
        let response: Value = self
            .http
            .get(format!("{}/getUpdates", self.base))
            .query(&[("timeout", "50"), ("offset", &self.offset.to_string())])
            .send()
            .await?
            .json()
            .await?;
        if response.get("ok") != Some(&json!(true)) {
            anyhow::bail!("getUpdates failed: {response}");
        }
        let updates = response
            .get("result")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if let Some(last) = updates.last() {
            if let Some(id) = last.get("update_id").and_then(Value::as_i64) {
                self.offset = id + 1;
            }
        }
        Ok(updates)
    }

    async fn handle_update(&mut self, update: Value) -> Result<()> {
        if let Some(callback) = update.get("callback_query") {
            return self.handle_callback(callback).await;
        }
        let Some(message) = update.get("message") else {
            return Ok(());
        };
        let chat_id = message
            .get("chat")
            .and_then(|c| c.get("id"))
            .and_then(Value::as_i64)
            .ok_or_else(|| anyhow!("message without chat id"))?;
        let user_id = message
            .get("from")
            .and_then(|c| c.get("id"))
            .and_then(Value::as_i64)
            .map(|v| v.to_string())
            .unwrap_or_default();
        if !self.allowed.contains(&user_id) {
            self.send(
                chat_id,
                "This Telegram account is not on the EXELYN allowlist.",
            )
            .await?;
            return Ok(());
        }
        if let Some(document) = message.get("document") {
            return self.handle_document(chat_id, document).await;
        }
        let text = message
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if text.is_empty() {
            self.send(chat_id, "Send a text task, a document, or /help.")
                .await?;
            return Ok(());
        }
        if let Some(rest) = text.strip_prefix("yes ") {
            if self.pending.contains_key(rest.trim()) {
                self.resolve(rest.trim(), true).await?;
                return Ok(());
            }
        }
        if let Some(rest) = text.strip_prefix("no ") {
            if self.pending.contains_key(rest.trim()) {
                self.resolve(rest.trim(), false).await?;
                return Ok(());
            }
        }
        if text.starts_with('/') {
            return self.handle_command(chat_id, &text).await;
        }
        self.start_turn(chat_id, text).await
    }

    async fn handle_command(&mut self, chat_id: i64, text: &str) -> Result<()> {
        let mut parts = text.splitn(2, char::is_whitespace);
        let command = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("").trim();
        match command {
            "/start" | "/help" => {
                self.send(
                    chat_id,
                    "EXELYN AGENT\n\nSend a task to run the agent.\n/new · /model [id] · /status · /approvals [mode] · /skills · /sessions · /swarm <goal> · /send <path> · /voice [on|off] · /sleep [on|off] · /roles · /mcp · /memory · /capsule [list|add|delete|search] · /agenda [list|add|delete] · /checkpoint [label] · /rollback <id> confirm\n\nDangerous commands ask for approval here before running.",
                )
                .await?;
            }
            "/new" => {
                let id = format!("tg-{chat_id}-{}", &uuid::Uuid::new_v4().to_string()[..8]);
                self.runtime.sessions.create("Telegram session").ok();
                self.sessions.insert(chat_id, id);
                self.send(chat_id, "Started a new session.").await?;
            }
            "/status" => {
                let config = self.runtime.config().await;
                let used = ProactiveBudget::new(&crate::config::home_root()).used_today();
                self.send(
                    chat_id,
                    format!(
                        "Provider: {}\nModel: {}\nApproval: {}\nWorkspace: {}\nAuto-TTS: {}\nSleep: {}\nAgenda: {}\nProactive budget: {}/{}",
                        config.provider.label(),
                        if config.model.is_empty() {
                            "(none)"
                        } else {
                            &config.model
                        },
                        config.approval_mode,
                        config.workdir().display(),
                        if config.auto_tts { "on" } else { "off" },
                        if self.runtime.sleep.manual() { "on" } else { "off" },
                        self.runtime.life.count().unwrap_or(0),
                        used,
                        config.proactive.max_proactive_calls_per_day
                    ),
                )
                .await?;
            }
            "/model" => {
                if rest.is_empty() {
                    match self.runtime.models().await {
                        Ok(models) => {
                            let body = models
                                .iter()
                                .take(25)
                                .map(|m| m.id.clone())
                                .collect::<Vec<_>>()
                                .join("\n");
                            self.send(chat_id, format!("Models:\n{body}\n\nUse /model <id>."))
                                .await?;
                        }
                        Err(error) => {
                            self.send(chat_id, format!("Could not load models: {error}"))
                                .await?
                        }
                    }
                } else {
                    match self.runtime.set_model(rest).await {
                        Ok(()) => self.send(chat_id, format!("Model set to {rest}.")).await?,
                        Err(error) => {
                            self.send(chat_id, format!("Could not set model: {error}"))
                                .await?
                        }
                    }
                }
            }
            "/approvals" => {
                let current = self.runtime.approvals.mode().await;
                let mode = if rest.is_empty() {
                    current.cycle()
                } else {
                    match rest.parse::<ApprovalMode>() {
                        Ok(mode) => mode,
                        Err(error) => {
                            self.send(chat_id, error.to_string()).await?;
                            return Ok(());
                        }
                    }
                };
                self.runtime.set_approval_mode(mode).await;
                self.send(chat_id, format!("Approval mode: {mode}")).await?;
            }
            "/skills" => match self.runtime.skills.list() {
                Ok(skills) if skills.is_empty() => {
                    self.send(chat_id, "No skills installed.").await?
                }
                Ok(skills) => {
                    let body = skills
                        .iter()
                        .map(|s| format!("{} — {}", s.name, s.description))
                        .collect::<Vec<_>>()
                        .join("\n");
                    self.send(chat_id, body).await?;
                }
                Err(error) => self.send(chat_id, format!("Skills error: {error}")).await?,
            },
            "/sessions" => {
                let list = self.runtime.sessions.list().unwrap_or_default();
                let body = list
                    .iter()
                    .take(10)
                    .map(|s| {
                        format!(
                            "{}  {}  ({} msgs)",
                            &s.id[..8.min(s.id.len())],
                            s.title,
                            s.messages
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let body = if body.is_empty() {
                    "No sessions yet.".to_string()
                } else {
                    body
                };
                self.send(chat_id, body).await?;
            }
            "/swarm" => {
                if rest.is_empty() {
                    self.send(chat_id, "Usage: /swarm <goal>").await?;
                } else {
                    let prompt = format!(
                        "Use the delegate tool with 3 independent sub-agents to make progress on this goal: {rest}. Give each a distinct role and then summarize."
                    );
                    self.start_turn(chat_id, prompt).await?;
                }
            }
            "/send" => {
                if rest.is_empty() {
                    self.send(chat_id, "Usage: /send <path>").await?;
                } else if let Err(error) = self.send_document(chat_id, rest).await {
                    self.send(chat_id, format!("Could not send file: {error}"))
                        .await?;
                }
            }
            "/voice" => {
                let action = rest.to_ascii_lowercase();
                let enabled = match action.as_str() {
                    "on" => true,
                    "off" => false,
                    "" | "status" => self.runtime.config().await.auto_tts,
                    _ => {
                        self.send(chat_id, "Usage: /voice [on|off|status]").await?;
                        return Ok(());
                    }
                };
                if action == "on" || action == "off" {
                    self.runtime.set_auto_tts(enabled).await?;
                }
                self.send(
                    chat_id,
                    format!(
                        "Auto-TTS {} ({})",
                        if enabled { "on" } else { "off" },
                        self.runtime.config().await.tts_voice
                    ),
                )
                .await?;
            }
            "/roles" => {
                let config = self.runtime.config().await;
                let body = config
                    .subagents
                    .roles
                    .iter()
                    .map(|(name, role)| {
                        format!(
                            "{name} — {}\ntools: {}\napproval: {}",
                            role.description,
                            if role.tools.is_empty() {
                                "safe default".to_string()
                            } else {
                                role.tools.join(", ")
                            },
                            role.approval
                                .map(|mode| mode.to_string())
                                .unwrap_or_else(|| "inherit".into())
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n");
                self.send(
                    chat_id,
                    if body.is_empty() {
                        "No roles configured.".into()
                    } else {
                        body
                    },
                )
                .await?;
            }
            "/mcp" => {
                self.runtime.mcp.ensure_ready().await;
                let status = self.runtime.mcp.status().await;
                let body = if status.is_empty() {
                    "No MCP servers configured.".to_string()
                } else {
                    status
                        .iter()
                        .map(|server| {
                            format!(
                                "{} — {} tools{}",
                                server.name,
                                server.tools,
                                server
                                    .error
                                    .as_deref()
                                    .map(|error| format!(" · {error}"))
                                    .unwrap_or_default()
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                self.send(chat_id, body).await?;
            }
            "/memory" => {
                let stats = self.runtime.memory.stats()?;
                self.send(
                    chat_id,
                    format!(
                        "Memory: {} entries in {} files · {} bytes · {} context chars · {} capsules",
                        stats.entries,
                        stats.files,
                        stats.bytes,
                        stats.context_chars,
                        self.runtime.capsules.count().unwrap_or(0)
                    ),
                )
                .await?;
            }
            "/capsule" => {
                let mut words = rest.splitn(2, char::is_whitespace);
                let action = words.next().unwrap_or("").to_ascii_lowercase();
                let value = words.next().unwrap_or("").trim();
                match action.as_str() {
                    "" | "list" => {
                        let body = match self.runtime.capsules.recent(20) {
                            Ok(items) if items.is_empty() => {
                                "Belum ada memory capsule.".to_string()
                            }
                            Ok(items) => items
                                .iter()
                                .map(format_capsule)
                                .collect::<Vec<_>>()
                                .join("\n"),
                            Err(error) => format!("Capsule error: {error}"),
                        };
                        self.send(chat_id, &body).await?;
                    }
                    "add" => {
                        if value.is_empty() {
                            self.send(chat_id, "Usage: /capsule add <catatan>").await?;
                        } else {
                            let session = self.sessions.get(&chat_id).cloned().unwrap_or_default();
                            match self.runtime.capsules.add(
                                value,
                                "note",
                                "manual",
                                "ditambahkan manual dari Telegram",
                                "telegram",
                                &session,
                            ) {
                                Ok(capsule) => {
                                    self.send(
                                        chat_id,
                                        &format!("Capsule #{} disimpan.", capsule.id),
                                    )
                                    .await?
                                }
                                Err(error) => {
                                    self.send(chat_id, &format!("Capsule error: {error}"))
                                        .await?
                                }
                            }
                        }
                    }
                    "delete" | "del" | "remove" => match value.parse::<i64>() {
                        Ok(id) => match self.runtime.capsules.remove(id) {
                            Ok(true) => {
                                self.send(chat_id, &format!("Capsule #{} dihapus.", id))
                                    .await?
                            }
                            Ok(false) => {
                                self.send(chat_id, &format!("Capsule #{} tidak ditemukan.", id))
                                    .await?
                            }
                            Err(error) => {
                                self.send(chat_id, &format!("Capsule error: {error}"))
                                    .await?
                            }
                        },
                        Err(_) => self.send(chat_id, "Usage: /capsule delete <id>").await?,
                    },
                    "search" | "find" => {
                        let body = match self.runtime.capsules.search(value, 20) {
                            Ok(items) if items.is_empty() => {
                                "Tidak ada capsule yang cocok.".to_string()
                            }
                            Ok(items) => items
                                .iter()
                                .map(format_capsule)
                                .collect::<Vec<_>>()
                                .join("\n"),
                            Err(error) => format!("Capsule error: {error}"),
                        };
                        self.send(chat_id, &body).await?;
                    }
                    _ => {
                        let body = match self.runtime.capsules.search(rest, 20) {
                            Ok(items) if items.is_empty() => {
                                "Tidak ada capsule yang cocok.".to_string()
                            }
                            Ok(items) => items
                                .iter()
                                .map(format_capsule)
                                .collect::<Vec<_>>()
                                .join("\n"),
                            Err(error) => format!("Capsule error: {error}"),
                        };
                        self.send(chat_id, &body).await?;
                    }
                }
            }
            "/agenda" | "/remind" => {
                let mut words = rest.splitn(2, char::is_whitespace);
                let action = words.next().unwrap_or("").to_ascii_lowercase();
                let value = words.next().unwrap_or("").trim();
                match action.as_str() {
                    "" | "list" => {
                        let body = match self.runtime.life.upcoming(20) {
                            Ok(items) if items.is_empty() => {
                                "Tidak ada agenda mendatang.".to_string()
                            }
                            Ok(items) => items
                                .iter()
                                .map(format_reminder)
                                .collect::<Vec<_>>()
                                .join("\n"),
                            Err(error) => format!("Agenda error: {error}"),
                        };
                        self.send(chat_id, &body).await?;
                    }
                    "delete" | "del" | "remove" => match value.parse::<i64>() {
                        Ok(id) => match self.runtime.life.remove(id) {
                            Ok(true) => {
                                self.send(chat_id, &format!("Agenda #{} dihapus.", id))
                                    .await?
                            }
                            Ok(false) => {
                                self.send(chat_id, &format!("Agenda #{} tidak ditemukan.", id))
                                    .await?
                            }
                            Err(error) => {
                                self.send(chat_id, &format!("Agenda error: {error}"))
                                    .await?
                            }
                        },
                        Err(_) => self.send(chat_id, "Usage: /agenda delete <id>").await?,
                    },
                    _ => {
                        let text = if action == "add" { value } else { rest };
                        let session = self.sessions.get(&chat_id).cloned().unwrap_or_default();
                        match self.runtime.life.observe(
                            text,
                            "ditambahkan manual dari Telegram",
                            "telegram",
                            &session,
                        ) {
                            Ok(items) if items.is_empty() => self.send(chat_id, "Tidak menemukan tanggal/jam. Contoh: /remind meeting besok jam 9.").await?,
                            Ok(items) => {
                                let body = items.iter().map(format_reminder).collect::<Vec<_>>().join("\n");
                                self.send(chat_id, &body).await?;
                            }
                            Err(error) => self.send(chat_id, &format!("Agenda error: {error}")).await?,
                        }
                    }
                }
            }
            "/checkpoint" | "/checkpoints" => {
                if rest.is_empty() {
                    let items = self.runtime.list_checkpoints()?;
                    let body = if items.is_empty() {
                        "No checkpoints yet.".to_string()
                    } else {
                        items
                            .iter()
                            .take(12)
                            .map(|item| {
                                format!("{}  {}  {} files", item.id, item.label, item.files)
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    self.send(chat_id, body).await?;
                } else {
                    let info = self.runtime.create_checkpoint("telegram", rest).await?;
                    self.send(
                        chat_id,
                        format!(
                            "Checkpoint {} saved: {} files, {} bytes.",
                            info.id, info.files, info.bytes
                        ),
                    )
                    .await?;
                }
            }
            "/rollback" => {
                let mut words = rest.split_whitespace();
                let id = words.next().unwrap_or("");
                let confirmed = words.any(|word| word == "confirm" || word == "--confirm");
                let purge = rest
                    .split_whitespace()
                    .any(|word| word == "purge" || word == "--purge");
                if id.is_empty() {
                    self.send(chat_id, "Usage: /rollback <id|latest> confirm [purge]")
                        .await?;
                } else if !confirmed {
                    self.send(
                        chat_id,
                        format!("Refusing to restore {id} without confirmation. Add `confirm`."),
                    )
                    .await?;
                } else {
                    let id = if id == "latest" {
                        self.runtime
                            .checkpoints
                            .latest()?
                            .map(|info| info.id)
                            .ok_or_else(|| anyhow::anyhow!("no checkpoints to restore"))?
                    } else {
                        id.to_string()
                    };
                    let info = self.runtime.restore_checkpoint(&id, purge).await?;
                    self.send(
                        chat_id,
                        format!(
                            "Restored {} ({} files, purge={}).",
                            info.id, info.files, purge
                        ),
                    )
                    .await?;
                }
            }
            "/sleep" => {
                let action = rest.to_ascii_lowercase();
                let sleeping = match action.as_str() {
                    "on" => true,
                    "off" => false,
                    "" => !self.runtime.sleep.manual(),
                    "status" => self.runtime.sleep.manual(),
                    _ => {
                        self.send(chat_id, "Usage: /sleep [on|off|status]").await?;
                        return Ok(());
                    }
                };
                self.runtime.set_sleeping(sleeping).await;
                self.send(
                    chat_id,
                    format!(
                        "Proactive daemon {}.",
                        if sleeping { "sleeping" } else { "awake" }
                    ),
                )
                .await?;
            }
            other => {
                self.send(chat_id, format!("Unknown command {other}. Try /help."))
                    .await?;
            }
        }
        Ok(())
    }

    async fn start_turn(&mut self, chat_id: i64, text: String) -> Result<()> {
        if self.busy.contains(&chat_id) {
            self.send(chat_id, "Still working on the previous task.")
                .await?;
            return Ok(());
        }
        let session = self
            .sessions
            .entry(chat_id)
            .or_insert_with(|| format!("tg-{chat_id}-{}", &uuid::Uuid::new_v4().to_string()[..8]))
            .clone();
        let agent = format!("tg-{chat_id}");
        self.busy.insert(chat_id);
        self.drafts.insert(agent.clone(), String::new());
        let runtime = self.runtime.clone();
        tokio::spawn(async move {
            let _ = runtime.run_turn(&session, &text, &agent).await;
        });
        Ok(())
    }

    async fn handle_event(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::TextDelta { agent, text } => {
                self.drafts.entry(agent).or_default().push_str(&text);
            }
            AgentEvent::ApprovalRequest {
                agent,
                id,
                tool,
                command,
                reason,
                ..
            } => {
                if let Some(chat_id) = self.chat_from_agent(&agent) {
                    self.pending.insert(id.clone(), chat_id);
                    let body = format!(
                        "Approval required\n\nTool: {tool}\nCommand: {command}\nReason: {reason}\n\nApprove with the button or reply `yes {id}` / `no {id}`."
                    );
                    let keyboard = json!({
                        "inline_keyboard": [[
                            {"text":"Approve","callback_data":format!("approve:{id}")},
                            {"text":"Deny","callback_data":format!("deny:{id}")}
                        ]]
                    });
                    let _ = self.send_with_markup(chat_id, &body, keyboard).await;
                }
            }
            AgentEvent::AgentSpawned { agent, role } => {
                if let Some(chat_id) = self.chat_from_agent(&agent) {
                    let _ = self
                        .send(chat_id, &format!("Sub-agent started: {role}"))
                        .await;
                }
            }
            AgentEvent::AgentDone { agent, summary } => {
                if let Some(chat_id) = self.chat_from_agent(&agent) {
                    let _ = self
                        .send(
                            chat_id,
                            &format!(
                                "Sub-agent finished: {}",
                                summary.chars().take(800).collect::<String>()
                            ),
                        )
                        .await;
                }
            }
            AgentEvent::TurnDone { agent } => {
                if let Some(chat_id) = self.chat_from_agent(&agent) {
                    self.busy.remove(&chat_id);
                    if let Some(draft) = self.drafts.remove(&agent) {
                        if !draft.trim().is_empty() {
                            let _ = self.send_long(chat_id, draft.trim()).await;
                            let _ = self.maybe_send_voice(chat_id, &draft).await;
                        }
                    }
                }
            }
            AgentEvent::ProactiveReport { text, audio } | AgentEvent::Reminder { text, audio } => {
                for user in self.allowed.clone() {
                    let Ok(chat_id) = user.parse::<i64>() else {
                        continue;
                    };
                    let _ = self.send_long(chat_id, &text).await;
                    if let Some(audio) = &audio {
                        let _ = self.send_voice_note(chat_id, audio.clone()).await;
                    } else {
                        let _ = self.maybe_send_voice(chat_id, &text).await;
                    }
                }
            }
            AgentEvent::Error(text) => {
                if let Some(chat_id) = self
                    .drafts
                    .keys()
                    .find_map(|agent| self.chat_from_agent(agent))
                {
                    let _ = self.send(chat_id, &format!("Agent error: {text}")).await;
                }
            }
            AgentEvent::Notice(text) => {
                for user in self.allowed.clone() {
                    if let Ok(chat_id) = user.parse::<i64>() {
                        let _ = self.send_long(chat_id, &text).await;
                    }
                }
            }
            _ => {}
        }
    }

    fn chat_from_agent(&self, agent: &str) -> Option<i64> {
        agent.strip_prefix("tg-").and_then(|v| v.parse().ok())
    }

    async fn handle_callback(&mut self, callback: &Value) -> Result<()> {
        let data = callback.get("data").and_then(Value::as_str).unwrap_or("");
        let callback_id = callback.get("id").and_then(Value::as_str).unwrap_or("");
        let user_id = callback
            .get("from")
            .and_then(|v| v.get("id"))
            .and_then(Value::as_i64)
            .map(|v| v.to_string())
            .unwrap_or_default();
        let allowed = self.allowed.contains(&user_id);
        let _ = self
            .http
            .post(format!("{}/answerCallbackQuery", self.base))
            .json(&json!({"callback_query_id": callback_id, "text": if allowed {"EXELYN approval"} else {"Not allowed"}}))
            .send()
            .await;
        if !allowed {
            return Ok(());
        }
        let Some((action, id)) = data.split_once(':') else {
            return Ok(());
        };
        if !self.pending.contains_key(id) {
            return Ok(());
        }
        self.resolve(id, action == "approve").await
    }

    async fn resolve(&mut self, id: &str, approved: bool) -> Result<()> {
        let Some(chat_id) = self.pending.remove(id) else {
            return Ok(());
        };
        self.runtime.approvals.resolve(id, approved).await;
        self.send(chat_id, if approved { "Approved." } else { "Denied." })
            .await
    }

    async fn handle_document(&mut self, chat_id: i64, document: &Value) -> Result<()> {
        let file_id = document
            .get("file_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        let file_name = document
            .get("file_name")
            .and_then(Value::as_str)
            .unwrap_or("telegram-upload.bin");
        if file_id.is_empty() {
            self.send(chat_id, "Telegram document has no file id.")
                .await?;
            return Ok(());
        }
        let info: Value = self
            .http
            .get(format!("{}/getFile", self.base))
            .query(&[("file_id", file_id)])
            .send()
            .await?
            .json()
            .await?;
        let path = info
            .get("result")
            .and_then(|v| v.get("file_path"))
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("Telegram getFile failed: {info}"))?;
        let bytes = self
            .http
            .get(format!(
                "https://api.telegram.org/file/bot{}/{}",
                self.token_tail(),
                path
            ))
            .send()
            .await?
            .bytes()
            .await?;
        let safe = file_name.replace(['/', '\\'], "_");
        std::fs::create_dir_all(&self.downloads)?;
        let target = self.downloads.join(format!(
            "{}-{}",
            &uuid::Uuid::new_v4().to_string()[..8],
            safe
        ));
        std::fs::write(&target, &bytes)?;
        self.send(
            chat_id,
            &format!("Received {file_name} ({} bytes).", bytes.len()),
        )
        .await?;
        self.start_turn(
            chat_id,
            format!("The user uploaded a document at {}. Inspect it and do what they asked in the accompanying message, or summarize it if no instruction was given.", target.display()),
        )
        .await
    }

    fn token_tail(&self) -> &str {
        self.base.rsplit("/bot").next().unwrap_or("")
    }

    async fn maybe_send_voice(&self, chat_id: i64, text: &str) -> Result<()> {
        if !self.runtime.config().await.auto_tts || text.trim().is_empty() {
            return Ok(());
        }
        let audio = self.runtime.voice.synthesize(text).await?;
        self.send_voice_note(chat_id, audio).await
    }

    async fn send_voice_note(&self, chat_id: i64, audio: Vec<u8>) -> Result<()> {
        let decoy = audio.clone();
        let voice_bytes = crate::tts::to_voice_ogg(&audio).await;
        let (body, name, mime) = match voice_bytes {
            Some(ogg) => (ogg, "exelyn-voice.ogg", "audio/ogg"),
            None => (decoy, "exelyn-voice.mp3", "audio/mpeg"),
        };
        let part = multipart::Part::bytes(body)
            .file_name(name.to_string())
            .mime_str(mime)?;
        let form = multipart::Form::new()
            .text("chat_id", chat_id.to_string())
            .part("voice", part);
        let response: Value = self
            .http
            .post(format!("{}/sendVoice", self.base))
            .multipart(form)
            .send()
            .await?
            .json()
            .await?;
        if response.get("ok") == Some(&json!(true)) {
            return Ok(());
        }
        let part = multipart::Part::bytes(audio)
            .file_name("exelyn-voice.mp3")
            .mime_str("audio/mpeg")?;
        let form = multipart::Form::new()
            .text("chat_id", chat_id.to_string())
            .text("title", "EXELYN report")
            .part("audio", part);
        let response: Value = self
            .http
            .post(format!("{}/sendAudio", self.base))
            .multipart(form)
            .send()
            .await?
            .json()
            .await?;
        if response.get("ok") != Some(&json!(true)) {
            anyhow::bail!("sendVoice/sendAudio failed: {response}");
        }
        Ok(())
    }

    async fn send_document(&self, chat_id: i64, path: &str) -> Result<()> {
        let root = self.runtime.config().await.workdir();
        let path = if Path::new(path).is_absolute() {
            PathBuf::from(path)
        } else {
            root.join(path)
        };
        let bytes = tokio::fs::read(&path)
            .await
            .with_context(|| format!("read {}", path.display()))?;
        let file_name = path
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or("file.bin")
            .to_string();
        let part = multipart::Part::bytes(bytes).file_name(file_name);
        let form = multipart::Form::new()
            .text("chat_id", chat_id.to_string())
            .part("document", part);
        let response: Value = self
            .http
            .post(format!("{}/sendDocument", self.base))
            .multipart(form)
            .send()
            .await?
            .json()
            .await?;
        if response.get("ok") != Some(&json!(true)) {
            anyhow::bail!("sendDocument failed: {response}");
        }
        Ok(())
    }

    async fn send(&self, chat_id: i64, text: impl AsRef<str>) -> Result<()> {
        self.send_long(chat_id, text.as_ref()).await
    }

    async fn send_long(&self, chat_id: i64, text: &str) -> Result<()> {
        let chars: Vec<char> = text.chars().collect();
        for chunk in chars.chunks(3900) {
            let chunk: String = chunk.iter().collect();
            let response: Value = self
                .http
                .post(format!("{}/sendMessage", self.base))
                .json(&json!({"chat_id": chat_id, "text": chunk, "disable_web_page_preview": true}))
                .send()
                .await?
                .json()
                .await?;
            if response.get("ok") != Some(&json!(true)) {
                anyhow::bail!("sendMessage failed: {response}");
            }
        }
        Ok(())
    }

    async fn send_with_markup(
        &self,
        chat_id: i64,
        text: impl AsRef<str>,
        markup: Value,
    ) -> Result<()> {
        let response: Value = self
            .http
            .post(format!("{}/sendMessage", self.base))
            .json(&json!({"chat_id": chat_id, "text": text.as_ref(), "reply_markup": markup, "disable_web_page_preview": true}))
            .send()
            .await?
            .json()
            .await?;
        if response.get("ok") != Some(&json!(true)) {
            anyhow::bail!("sendMessage failed: {response}");
        }
        Ok(())
    }
}

fn format_capsule(capsule: &crate::memory::contradiction::Capsule) -> String {
    format!(
        "#{}  {}  [{}] {}\n    konteks: {}",
        capsule.id,
        capsule.created_at.chars().take(16).collect::<String>(),
        capsule.kind,
        capsule.content,
        capsule.context.chars().take(220).collect::<String>()
    )
}

fn format_reminder(reminder: &crate::daemon::life_assistant::SmartReminder) -> String {
    let due = reminder
        .due_local()
        .map(|date| date.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| reminder.due_at.clone());
    format!(
        "#{}  {}  [{}] {}\n    konteks: {}",
        reminder.id,
        due,
        reminder.status,
        reminder.summary,
        reminder.context.chars().take(220).collect::<String>()
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn telegram_is_the_only_transport() {
        let source = std::fs::read_to_string(file!()).unwrap();
        assert!(source.contains("https://api.telegram.org"));
        assert!(source.contains("getUpdates"));
    }
}
