use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use crossterm::event::{Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use futures_util::StreamExt;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block as UiBlock, Borders, Clear, Paragraph, Wrap};
use ratatui::{Frame, Terminal};
use tokio::sync::mpsc;

use crate::agent::Runtime;
use crate::config::ApprovalMode;
use crate::sessions::SessionMeta;
use crate::types::AgentEvent;

const BG: Color = Color::Rgb(10, 10, 11);
const PANEL: Color = Color::Rgb(17, 17, 19);
const BORDER: Color = Color::Rgb(39, 39, 42);
const TEXT: Color = Color::Rgb(229, 231, 235);
const MUTED: Color = Color::Rgb(107, 114, 128);
const CYAN: Color = Color::Rgb(34, 211, 238);
const EMERALD: Color = Color::Rgb(52, 211, 153);
const VIOLET: Color = Color::Rgb(167, 139, 250);
const AMBER: Color = Color::Rgb(251, 191, 36);
const RED: Color = Color::Rgb(248, 113, 113);

const BANNER: &str = include_str!("../assets/banner.txt");
const SLASHES: &[(&str, &str)] = &[
    ("/help", "show every command"),
    ("/model", "list or switch models"),
    ("/approvals", "smart · manual · off"),
    ("/skills", "installed skills or search"),
    ("/skill", "read one skill"),
    ("/sessions", "resume a session"),
    ("/status", "runtime status"),
    ("/checkpoint", "snapshot or list workspaces"),
    ("/rollback", "restore a checkpoint"),
    ("/roles", "sub-agent roles and tools"),
    ("/mcp", "MCP servers and tools"),
    ("/swarm", "delegate parallel sub-agents"),
    ("/cron", "scheduled jobs"),
    ("/memory", "search persistent memory"),
    ("/capsule", "memory capsules · add · delete · search"),
    ("/agenda", "upcoming agenda with context"),
    ("/remind", "agenda alias"),
    ("/voice", "auto-TTS on · off · status"),
    ("/sleep", "pause proactive daemon"),
    ("/tools", "tool catalogue"),
    ("/new", "new session"),
    ("/clear", "clear transcript"),
    ("/quit", "leave EXELYN"),
    ("/reset", "new session"),
    ("/exit", "leave EXELYN"),
    ("/agents", "agents and roles"),
    ("/usage", "runtime usage"),
    ("/history", "session history"),
    ("/resume", "resume a session"),
    ("/config", "show active config"),
    ("/logs", "log location"),
    ("/save", "sessions are saved automatically"),
    ("/branch", "branch this session"),
    ("/compress", "compress context"),
    ("/retry", "retry the last turn"),
    ("/undo", "undo the last assistant block"),
    ("/rewind", "rewind the last turn"),
    ("/stop", "stop the current turn"),
    ("/queue", "queue the next prompt"),
    ("/steer", "steer the current turn"),
    ("/btw", "add a side note"),
    ("/bg", "move the task to background"),
    ("/personality", "agent personality"),
    ("/reasoning", "reasoning level"),
    ("/fast", "fast mode"),
    ("/busy", "busy mode"),
    ("/verbose", "verbose output"),
    ("/yolo", "skip approvals"),
    ("/image", "attach an image"),
    ("/browser", "browser tools"),
    ("/plugins", "plugin manager"),
    ("/connectors", "connectors"),
    ("/journey", "session journey"),
    ("/replay", "replay a session"),
    ("/replay-diff", "replay diff"),
    ("/pet", "cat companions"),
    ("/theme", "TUI theme"),
    ("/skin", "TUI skin"),
    ("/theme-info", "theme diagnostics"),
    ("/density", "layout density"),
    ("/details", "tool detail density"),
    ("/focus", "focus mode"),
    ("/battery", "battery indicator"),
    ("/indicator", "status indicator"),
    ("/statusbar", "status bar"),
    ("/timestamps", "timestamps"),
    ("/title", "set the window title"),
    ("/mouse", "mouse capture"),
    ("/redraw", "redraw the screen"),
    ("/copy", "copy the last response"),
    ("/paste", "paste from clipboard"),
    ("/prompt", "prompt tools"),
    ("/terminal-setup", "terminal setup"),
    ("/fortune", "fortune"),
    ("/wake", "wake the proactive daemon"),
    ("/billing", "billing (hidden)"),
    ("/topup", "billing (hidden)"),
    ("/subscription", "billing (hidden)"),
    ("/setup", "configuration wizard"),
    ("/update", "check for updates"),
    ("/reload", "reload configuration"),
    ("/widgets-reload", "reload TUI widgets"),
    ("/heapdump", "memory heap snapshot"),
    ("/mem", "memory diagnostics"),
    ("/debug", "debug diagnostics"),
];

#[derive(Clone, Debug)]
enum BlockKind {
    User {
        text: String,
    },
    Assistant {
        agent: String,
        text: String,
    },
    Tool {
        agent: String,
        id: String,
        name: String,
        args: String,
        state: ToolState,
        output: String,
    },
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToolState {
    Running,
    Ok,
    Failed,
    Denied,
}

#[derive(Clone, Debug)]
struct Block {
    kind: BlockKind,
}

#[derive(Clone, Debug)]
struct AgentRow {
    role: String,
    state: String,
    detail: String,
    done: bool,
}

struct PendingApproval {
    id: String,
    tool: String,
    command: String,
    reason: String,
    agent: String,
}

struct App {
    runtime: Arc<Runtime>,
    rx: mpsc::UnboundedReceiver<AgentEvent>,
    blocks: Vec<Block>,
    input: String,
    cursor: usize,
    slash_index: usize,
    history: Vec<String>,
    history_index: Option<usize>,
    scroll: u16,
    auto_scroll: bool,
    busy: bool,
    quit: bool,
    approval: Option<PendingApproval>,
    approval_answered: Option<bool>,
    sessions: Vec<SessionMeta>,
    session_id: String,
    provider: String,
    model: String,
    approval_mode: ApprovalMode,
    cwd: String,
    agents: BTreeMap<String, AgentRow>,
    voice_buffer: String,
    cat_tick: u64,
    started: std::time::Instant,
}

impl App {
    fn new(
        runtime: Arc<Runtime>,
        rx: mpsc::UnboundedReceiver<AgentEvent>,
        session_id: String,
        sessions: Vec<SessionMeta>,
    ) -> Self {
        let mut agents = BTreeMap::new();
        agents.insert(
            "main".into(),
            AgentRow {
                role: "lead".into(),
                state: "idle".into(),
                detail: String::new(),
                done: false,
            },
        );
        Self {
            runtime,
            rx,
            blocks: Vec::new(),
            input: String::new(),
            cursor: 0,
            slash_index: 0,
            history: Vec::new(),
            history_index: None,
            scroll: 0,
            auto_scroll: true,
            busy: false,
            quit: false,
            approval: None,
            approval_answered: None,
            sessions,
            session_id,
            provider: String::new(),
            model: String::new(),
            approval_mode: ApprovalMode::Smart,
            cwd: String::new(),
            agents,
            voice_buffer: String::new(),
            cat_tick: 0,
            started: std::time::Instant::now(),
        }
    }

    async fn refresh_header(&mut self) {
        let config = self.runtime.config().await;
        self.provider = config.provider.label().to_string();
        self.model = if config.model.is_empty() {
            "no model".into()
        } else {
            config.model.clone()
        };
        self.approval_mode = config.approval_mode;
        self.cwd = config.workdir().display().to_string();
        self.sessions = self.runtime.sessions.list().unwrap_or_default();
    }

    fn load_session(&mut self, session: &crate::sessions::Session) {
        self.blocks = session
            .messages
            .iter()
            .filter_map(|message| match message.role.as_str() {
                "user" => message.content.as_ref().map(|text| Block {
                    kind: BlockKind::User { text: text.clone() },
                }),
                "assistant" => message
                    .content
                    .as_ref()
                    .filter(|text| !text.trim().is_empty())
                    .map(|text| Block {
                        kind: BlockKind::Assistant {
                            agent: "main".into(),
                            text: text.clone(),
                        },
                    }),
                "tool" => Some(Block {
                    kind: BlockKind::Tool {
                        agent: "main".into(),
                        id: message.tool_call_id.clone().unwrap_or_default(),
                        name: message.name.clone().unwrap_or_else(|| "tool".into()),
                        args: String::new(),
                        state: ToolState::Ok,
                        output: message.content.clone().unwrap_or_default(),
                    },
                }),
                _ => None,
            })
            .collect();
        self.scroll = u16::MAX;
        self.auto_scroll = true;
    }

    fn notice(&mut self, text: impl Into<String>) {
        self.blocks.push(Block {
            kind: BlockKind::Assistant {
                agent: "system".into(),
                text: text.into(),
            },
        });
        self.scroll = u16::MAX;
    }

    fn error(&mut self, text: impl Into<String>) {
        self.blocks.push(Block {
            kind: BlockKind::Error,
        });
        self.blocks.push(Block {
            kind: BlockKind::Assistant {
                agent: "system".into(),
                text: text.into(),
            },
        });
        self.scroll = u16::MAX;
    }

    fn handle_event(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::TextDelta { agent, text } => {
                self.voice_buffer.push_str(&text);
                self.flush_voice_sentences();
                if let Some(Block {
                    kind:
                        BlockKind::Assistant {
                            agent: last,
                            text: body,
                        },
                }) = self.blocks.last_mut()
                {
                    if *last == agent {
                        body.push_str(&text);
                        if self.auto_scroll {
                            self.scroll = u16::MAX;
                        }
                        return;
                    }
                }
                self.blocks.push(Block {
                    kind: BlockKind::Assistant { agent, text },
                });
                self.scroll = u16::MAX;
            }
            AgentEvent::ToolStart {
                agent,
                id,
                name,
                args,
            } => {
                self.agents
                    .entry(agent.clone())
                    .or_insert(AgentRow {
                        role: agent.clone(),
                        state: "running".into(),
                        detail: String::new(),
                        done: false,
                    })
                    .state = "tool".into();
                self.blocks.push(Block {
                    kind: BlockKind::Tool {
                        agent,
                        id,
                        name,
                        args,
                        state: ToolState::Running,
                        output: String::new(),
                    },
                });
                self.scroll = u16::MAX;
            }
            AgentEvent::ToolResult { id, ok, output } => {
                if let Some(Block { kind: BlockKind::Tool { state, output: body, .. } }) = self
                    .blocks
                    .iter_mut()
                    .rev()
                    .find(|block| matches!(&block.kind, BlockKind::Tool { id: other, .. } if *other == id))
                {
                    *state = if ok {
                        ToolState::Ok
                    } else if output.to_ascii_lowercase().contains("denied") {
                        ToolState::Denied
                    } else {
                        ToolState::Failed
                    };
                    *body = output;
                }
                self.scroll = u16::MAX;
            }
            AgentEvent::ApprovalRequest {
                agent,
                id,
                tool,
                command,
                reason,
                ..
            } => {
                self.approval = Some(PendingApproval {
                    id,
                    tool,
                    command,
                    reason,
                    agent,
                });
            }
            AgentEvent::ApprovalResolved { approved } => {
                self.approval = None;
                self.approval_answered = Some(approved);
            }
            AgentEvent::AgentSpawned { agent, role } => {
                self.agents.insert(
                    agent,
                    AgentRow {
                        role,
                        state: "starting".into(),
                        detail: String::new(),
                        done: false,
                    },
                );
            }
            AgentEvent::AgentStatus {
                agent,
                state,
                detail,
            } => {
                let row = self.agents.entry(agent.clone()).or_insert(AgentRow {
                    role: agent,
                    state: state.clone(),
                    detail: detail.clone(),
                    done: false,
                });
                row.state = state;
                row.detail = detail;
            }
            AgentEvent::AgentDone { agent, summary } => {
                if let Some(row) = self.agents.get_mut(&agent) {
                    row.state = "done".into();
                    row.done = true;
                    row.detail = summary.chars().take(90).collect();
                }
            }
            AgentEvent::TurnDone { agent } => {
                if agent == "main" || agent == "daemon" {
                    self.flush_voice_all();
                }
                if agent == "main" {
                    self.busy = false;
                    if let Some(row) = self.agents.get_mut("main") {
                        row.state = "idle".into();
                    }
                    self.sessions = self.runtime.sessions.list().unwrap_or_default();
                }
            }
            AgentEvent::ProactiveReport { text, .. } => {
                // The report already streamed into the transcript and through
                // auto-TTS; this event exists for channels that need a complete
                // payload, such as Telegram voice notes.
                self.notice(format!(
                    "Living daemon report delivered ({} chars).",
                    text.chars().count()
                ));
            }
            AgentEvent::Reminder { text, audio } => {
                self.notice(text);
                if let Some(audio) = audio {
                    tokio::spawn(async move {
                        let _ = crate::tts::play_mp3(&audio).await;
                    });
                }
            }
            AgentEvent::Notice(text) => self.notice(text),
            AgentEvent::Error(text) => self.error(text),
        }
    }

    async fn submit(&mut self) {
        let input = self.input.trim().to_string();
        if input.is_empty() {
            return;
        }
        self.input.clear();
        self.cursor = 0;
        self.history.push(input.clone());
        self.history_index = None;
        self.auto_scroll = true;

        if input.starts_with('/') {
            self.slash(&input).await;
            return;
        }

        self.blocks.push(Block {
            kind: BlockKind::User {
                text: input.clone(),
            },
        });
        self.blocks.push(Block {
            kind: BlockKind::Assistant {
                agent: "main".into(),
                text: String::new(),
            },
        });
        self.busy = true;
        let runtime = self.runtime.clone();
        let session_id = self.session_id.clone();
        tokio::spawn(async move {
            let _ = runtime.run_turn(&session_id, &input, "main").await;
        });
    }

    fn flush_voice_sentences(&mut self) {
        let (sentences, rest) = crate::tts::take_sentences(&self.voice_buffer);
        self.voice_buffer = rest;
        for sentence in sentences {
            self.runtime.voice.say(&sentence);
        }
    }

    fn flush_voice_all(&mut self) {
        let text = std::mem::take(&mut self.voice_buffer);
        let text = text.trim();
        if !text.is_empty() {
            self.runtime.voice.say(text);
        }
    }

    async fn slash(&mut self, input: &str) {
        let mut parts = input.splitn(2, char::is_whitespace);
        let command = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("").trim();
        match command {
            "/quit" | "/exit" => self.quit = true,
            "/help" => {
                let mut text = String::from("Commands\n");
                for (name, description) in SLASHES {
                    text.push_str(&format!("  {name:<12} {description}\n"));
                }
                text.push_str("\nShortcuts: Enter send · Tab complete · Ctrl+N new · Ctrl+C quit");
                self.notice(text);
            }
            "/clear" => {
                self.blocks.clear();
                self.scroll = 0;
            }
            "/new" => {
                if let Ok(session) = self.runtime.sessions.create("New session") {
                    self.session_id = session.id;
                    self.blocks.clear();
                    self.sessions = self.runtime.sessions.list().unwrap_or_default();
                    self.notice("Started a new session.");
                }
            }
            "/sessions" => {
                if !rest.is_empty() {
                    if let Ok(Some(session)) = self.runtime.sessions.load(rest) {
                        self.session_id = session.id.clone();
                        self.load_session(&session);
                        self.notice(format!("Resumed session: {}", session.title));
                    } else {
                        self.error(format!("Session {rest:?} not found."));
                    }
                } else {
                    let list = self
                        .sessions
                        .iter()
                        .take(12)
                        .map(|session| format!("{}  {}  ({} msgs)", &session.id[..8.min(session.id.len())], session.title, session.messages))
                        .collect::<Vec<_>>()
                        .join("\n");
                    self.notice(if list.is_empty() { "No sessions yet.".into() } else { list });
                }
            }
            "/status" => {
                let config = self.runtime.config().await;
                let sleep = self
                    .runtime
                    .sleep
                    .is_sleeping(&config.proactive.sleep_hours, chrono::Local::now());
                let approval = self.runtime.approval_mode_for("main").await;
                let text = format!(
                    "Provider  {}\nModel     {}\nApproval  {}\nWorkspace {}\nSession   {}\nAuto-TTS  {}\nVoice     {}\nSleep     {}\nUptime    {}s",
                    self.provider,
                    self.model,
                    approval,
                    self.cwd,
                    &self.session_id[..8.min(self.session_id.len())],
                    if config.auto_tts { "on" } else { "off" },
                    config.tts_voice,
                    if sleep { "on" } else { "off" },
                    self.started.elapsed().as_secs()
                );
                let agenda = self.runtime.life.count().unwrap_or(0);
                let text = format!("{text}\nAgenda    {agenda} mendatang");
                self.notice(text);
            }
            "/approvals" => {
                let mode = match rest {
                    "" => self.approval_mode.cycle(),
                    other => match other.parse::<ApprovalMode>() {
                        Ok(mode) => mode,
                        Err(error) => {
                            self.error(error.to_string());
                            return;
                        }
                    },
                };
                self.runtime.set_approval_mode(mode).await;
                self.approval_mode = mode;
                self.notice(format!("Approval mode: {mode}"));
            }
            "/voice" => {
                if rest.contains("Neural") || rest.starts_with("id-") {
                    if let Err(error) = self.runtime.set_tts_voice(rest).await {
                        self.error(error.to_string());
                    } else {
                        self.notice(format!("Voice set to {rest}."));
                    }
                    return;
                }
                let action = rest.to_ascii_lowercase();
                match action.as_str() {
                    "on" | "off" => {
                        let enabled = action == "on";
                        if let Err(error) = self.runtime.set_auto_tts(enabled).await {
                            self.error(error.to_string());
                        } else {
                            self.notice(format!(
                                "Auto-TTS {} ({}).",
                                if enabled { "on" } else { "off" },
                                self.runtime.config().await.tts_voice
                            ));
                        }
                    }
                    "" | "status" => {
                        let config = self.runtime.config().await;
                        self.notice(format!(
                            "Auto-TTS: {}\nVoice: {}\nPlayers: mpv → ffplay → paplay → aplay",
                            if config.auto_tts { "on" } else { "off" },
                            config.tts_voice
                        ));
                    }
                    _ => self.notice("Usage: /voice on | off | status"),
                }
            }
            "/sleep" => {
                let action = rest.to_ascii_lowercase();
                let sleeping = match action.as_str() {
                    "on" => true,
                    "off" => false,
                    "" => self.runtime.sleep.toggle_manual(),
                    "status" => self.runtime.sleep.manual(),
                    _ => {
                        self.notice("Usage: /sleep [on|off|status]");
                        return;
                    }
                };
                self.runtime.set_sleeping(sleeping).await;
                let config = self.runtime.config().await;
                let window = if crate::daemon::living::in_sleep_window(
                    &config.proactive.sleep_hours,
                    chrono::Local::now(),
                ) {
                    " (inside scheduled sleep window)"
                } else {
                    ""
                };
                self.notice(format!(
                    "Proactive daemon {} — manual sleep {}{}.",
                    if sleeping { "sleeping" } else { "awake" },
                    if sleeping { "on" } else { "off" },
                    window
                ));
            }
            "/model" => {
                let requested = if rest.eq_ignore_ascii_case("free") {
                    match self.runtime.models().await {
                        Ok(models) => models
                            .iter()
                            .find(|model| model.free)
                            .map(|model| model.id.clone())
                            .unwrap_or_else(|| "kilo-auto/free".into()),
                        Err(error) => {
                            self.error(error.to_string());
                            return;
                        }
                    }
                } else {
                    rest.to_string()
                };
                if !requested.is_empty() {
                    match self.runtime.set_model(&requested).await {
                        Ok(()) => {
                            self.model = requested.clone();
                            self.notice(format!("Model set to {requested}"));
                        }
                        Err(error) => self.error(error.to_string()),
                    }
                } else {
                    match self.runtime.models().await {
                        Ok(models) => {
                            let body = models
                                .iter()
                                .take(40)
                                .map(|model| {
                                    format!(
                                        "  {}  {}{}",
                                        model.id,
                                        model.name,
                                        if model.free { "  [free]" } else { "" }
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join("\n");
                            self.notice(format!("Models from {}:\n{}\n\nUse /model <id> or /model free to switch.", self.provider, body));
                        }
                        Err(error) => self.error(error.to_string()),
                    }
                }
            }
            "/skills" => {
                let result = if rest.trim().is_empty() {
                    self.runtime.skills.list()
                } else {
                    self.runtime.skills.search(rest.trim(), 12)
                };
                match result {
                    Ok(skills) if skills.is_empty() => self.notice("No skills installed. Add Markdown files under ~/.exelyn/skills/."),
                    Ok(skills) => self.notice(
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
                            .join("\n"),
                    ),
                    Err(error) => self.error(error.to_string()),
                }
            }
            "/skill" => {
                if rest.trim().is_empty() {
                    self.notice("Usage: /skill <name>");
                } else {
                    match self.runtime.skills.record_use(rest.trim()) {
                        Ok(Some(skill)) => self.notice(format!(
                            "{} v{} · {} uses · {}\n\n{}",
                            skill.name, skill.version, skill.uses, skill.description, skill.body
                        )),
                        Ok(None) => self.error(format!("Skill {:?} not found.", rest.trim())),
                        Err(error) => self.error(error.to_string()),
                    }
                }
            }
            "/capsule" => {
                let mut words = rest.splitn(2, char::is_whitespace);
                let action = words.next().unwrap_or("").to_ascii_lowercase();
                let value = words.next().unwrap_or("").trim();
                match action.as_str() {
                    "" | "list" => match self.runtime.capsules.recent(20) {
                        Ok(items) if items.is_empty() => self.notice("Belum ada memory capsule."),
                        Ok(items) => self.notice(items.iter().map(format_capsule).collect::<Vec<_>>().join("\n")),
                        Err(error) => self.error(error.to_string()),
                    },
                    "add" => {
                        if value.is_empty() {
                            self.notice("Usage: /capsule add <catatan>");
                        } else {
                            match self.runtime.capsules.add(
                                value,
                                "note",
                                "manual",
                                "ditambahkan manual dari TUI",
                                "tui",
                                &self.session_id,
                            ) {
                                Ok(capsule) => self.notice(format!("Capsule #{} disimpan.", capsule.id)),
                                Err(error) => self.error(error.to_string()),
                            }
                        }
                    }
                    "delete" | "del" | "remove" => match value.parse::<i64>() {
                        Ok(id) => match self.runtime.capsules.remove(id) {
                            Ok(true) => self.notice(format!("Capsule #{} dihapus.", id)),
                            Ok(false) => self.error(format!("Capsule #{} tidak ditemukan.", id)),
                            Err(error) => self.error(error.to_string()),
                        },
                        Err(_) => self.notice("Usage: /capsule delete <id>"),
                    },
                    "search" | "find" => match self.runtime.capsules.search(value, 20) {
                        Ok(items) if items.is_empty() => self.notice("Tidak ada capsule yang cocok."),
                        Ok(items) => self.notice(items.iter().map(format_capsule).collect::<Vec<_>>().join("\n")),
                        Err(error) => self.error(error.to_string()),
                    },
                    _ => match self.runtime.capsules.search(rest, 20) {
                        Ok(items) if items.is_empty() => self.notice("Tidak ada capsule yang cocok."),
                        Ok(items) => self.notice(items.iter().map(format_capsule).collect::<Vec<_>>().join("\n")),
                        Err(error) => self.error(error.to_string()),
                    },
                }
            }
            "/agenda" | "/remind" => {
                let mut words = rest.splitn(2, char::is_whitespace);
                let action = words.next().unwrap_or("").to_ascii_lowercase();
                let value = words.next().unwrap_or("").trim();
                match action.as_str() {
                    "" | "list" => match self.runtime.life.upcoming(20) {
                        Ok(items) if items.is_empty() => self.notice("Tidak ada agenda mendatang."),
                        Ok(items) => self.notice(items.iter().map(format_reminder).collect::<Vec<_>>().join("\n")),
                        Err(error) => self.error(error.to_string()),
                    },
                    "delete" | "del" | "remove" => match value.parse::<i64>() {
                        Ok(id) => match self.runtime.life.remove(id) {
                            Ok(true) => self.notice(format!("Agenda #{} dihapus.", id)),
                            Ok(false) => self.error(format!("Agenda #{} tidak ditemukan.", id)),
                            Err(error) => self.error(error.to_string()),
                        },
                        Err(_) => self.notice("Usage: /agenda delete <id>"),
                    },
                    _ => {
                        let text = if action == "add" { value } else { rest };
                        match self.runtime.life.observe(
                            text,
                            "ditambahkan manual dari TUI",
                            "tui",
                            &self.session_id,
                        ) {
                            Ok(items) if items.is_empty() => self.error("Tidak menemukan tanggal/jam. Contoh: /remind meeting besok jam 9."),
                            Ok(items) => self.notice(items.iter().map(format_reminder).collect::<Vec<_>>().join("\n")),
                            Err(error) => self.error(error.to_string()),
                        }
                    }
                }
            }
            "/cron" => match self.runtime.cron.list() {
                Ok(jobs) if jobs.is_empty() => self.notice("No scheduled jobs. Ask the agent to use cron_add, or edit ~/.exelyn/cron.json."),
                Ok(jobs) => self.notice(jobs.iter().map(|job| format!("{}  {}  {}  {}", job.id, job.name, job.schedule, if job.enabled { "enabled" } else { "paused" })).collect::<Vec<_>>().join("\n")),
                Err(error) => self.error(error.to_string()),
            },
            "/memory" => {
                if rest == "stats" {
                    match self.runtime.memory.stats() {
                        Ok(stats) => self.notice(format!(
                            "Memory: {} entries in {} files · {} bytes · {} index bytes · {} context chars",
                            stats.entries, stats.files, stats.bytes, stats.index_bytes, stats.context_chars
                        )),
                        Err(error) => self.error(error.to_string()),
                    }
                } else if rest.is_empty() {
                    let text = self.runtime.memory.context(4000);
                    self.notice(if text.is_empty() { "Memory is empty." .into() } else { text });
                } else {
                    match self.runtime.memory.search(rest, 20) {
                        Ok(hits) => self.notice(if hits.is_empty() { "No matching memories.".into() } else { hits.join("\n") }),
                        Err(error) => self.error(error.to_string()),
                    }
                }
            }
            "/checkpoint" | "/checkpoints" => {
                if rest.is_empty() {
                    match self.runtime.list_checkpoints() {
                        Ok(items) if items.is_empty() => self.notice("No checkpoints yet. Use /checkpoint <label> to create one."),
                        Ok(items) => self.notice(items.iter().take(12).map(|item| format!("{}  {}  {} files  {} bytes", item.id, item.label, item.files, item.bytes)).collect::<Vec<_>>().join("\n")),
                        Err(error) => self.error(error.to_string()),
                    }
                } else {
                    match self.runtime.create_checkpoint(&self.session_id, rest).await {
                        Ok(info) => self.notice(format!("Checkpoint {} saved: {} files, {} bytes, {} skipped. Restore with /rollback {} confirm", info.id, info.files, info.bytes, info.skipped, info.id)),
                        Err(error) => self.error(error.to_string()),
                    }
                }
            }
            "/rollback" => {
                let mut words = rest.split_whitespace();
                let id = words.next().unwrap_or("");
                let confirmed = words.any(|word| word == "confirm" || word == "--confirm");
                let purge = rest.split_whitespace().any(|word| word == "purge" || word == "--purge");
                if id.is_empty() {
                    match self.runtime.list_checkpoints() {
                        Ok(items) if items.is_empty() => self.notice("No checkpoints to restore."),
                        Ok(items) => self.notice(items.iter().take(12).map(|item| format!("{}  {}  {} files", item.id, item.label, item.files)).collect::<Vec<_>>().join("\n") + "\n\nUse /rollback <id> confirm [purge]."),
                        Err(error) => self.error(error.to_string()),
                    }
                } else if !confirmed {
                    self.notice(format!("Refusing to restore {id} without confirmation. Run /rollback {id} confirm [purge]."));
                } else {
                    let id = if id == "latest" {
                        match self.runtime.checkpoints.latest() {
                            Ok(Some(info)) => info.id,
                            Ok(None) => { self.notice("No checkpoints to restore."); return; }
                            Err(error) => { self.error(error.to_string()); return; }
                        }
                    } else {
                        id.to_string()
                    };
                    match self.runtime.restore_checkpoint(&id, purge).await {
                        Ok(info) => self.notice(format!("Restored checkpoint {} ({} files, purge={}).", info.id, info.files, purge)),
                        Err(error) => self.error(error.to_string()),
                    }
                }
            }
            "/roles" => {
                let config = self.runtime.config().await;
                let body = config.subagents.roles.iter().map(|(name, role)| {
                    format!("{name} — {}\n  tools: {}\n  approval: {}", role.description, if role.tools.is_empty() { "safe default".into() } else { role.tools.join(", ") }, role.approval.map(|mode| mode.to_string()).unwrap_or_else(|| "inherit".into()))
                }).collect::<Vec<_>>().join("\n");
                self.notice(if body.is_empty() { "No sub-agent roles configured.".into() } else { body });
            }
            "/mcp" => {
                self.runtime.mcp.ensure_ready().await;
                let status = self.runtime.mcp.status().await;
                if status.is_empty() {
                    self.notice("No MCP servers configured. Add them under `mcp.servers` in ~/.exelyn/config.yaml.");
                } else {
                    let body = status.iter().map(|server| format!("{} — {} tools{}", server.name, server.tools, server.error.as_deref().map(|error| format!(" · {error}")).unwrap_or_default())).collect::<Vec<_>>().join("\n");
                    self.notice(format!("{body}\n\nTools: {}", self.runtime.mcp.tools().await.iter().map(|tool| tool.exposed.clone()).collect::<Vec<_>>().join(", ")));
                }
            }
            "/tools" => {
                let mut names = crate::agent::tool_schema_summary();
                names.extend(self.runtime.mcp.tools().await.into_iter().map(|tool| tool.exposed));
                self.notice(format!("Tools: {}", names.join(", ")));
            }
            "/swarm" => {
                if rest.is_empty() {
                    self.notice("Usage: /swarm <goal>. The lead agent will delegate independent parts to parallel sub-agents.");
                } else {
                    let prompt = format!(
                        "Use the delegate tool with 3 independent sub-agents to make progress on this goal: {rest}. Give each a distinct role, then summarize their reports and finish the work yourself."
                    );
                    self.input = prompt;
                    self.cursor = self.input.chars().count();
                    Box::pin(self.submit()).await;
                }
            }
            "/reset" => Box::pin(self.slash("/new")).await,
            "/agents" => Box::pin(self.slash("/roles")).await,
            "/usage" => Box::pin(self.slash("/status")).await,
            "/history" | "/resume" => Box::pin(self.slash("/sessions")).await,
            "/config" => {
                let config = self.runtime.config().await;
                self.notice(format!(
                    "Config    {}
Provider  {}
Model     {}
Workspace {}",
                    crate::config::active_config_path(&crate::config::home_root()).display(),
                    config.provider.label(),
                    if config.model.is_empty() { "(not selected)" } else { &config.model },
                    config.workdir().display()
                ));
            }
            "/logs" => {
                let logs = crate::config::home_root().join("logs");
                self.notice(format!("Logs: {}", logs.display()));
            }
            "/save" => self.notice("Sessions are saved automatically."),
            "/branch" => {
                if let Ok(session) = self.runtime.sessions.create("Branch session") {
                    self.session_id = session.id;
                    self.blocks.clear();
                    self.sessions = self.runtime.sessions.list().unwrap_or_default();
                    self.notice("Started a branch session.");
                }
            }
            "/stop" => {
                self.busy = false;
                self.notice("Stop requested. The current provider stream will finish its in-flight request.");
            }
            "/undo" | "/rewind" => {
                if matches!(self.blocks.last().map(|block| &block.kind), Some(BlockKind::Assistant { .. } | BlockKind::Tool { .. } | BlockKind::Error)) {
                    self.blocks.pop();
                    self.notice("Removed the last assistant/tool block.");
                } else {
                    self.notice("Nothing to undo.");
                }
            }
            "/retry" => {
                if let Some(text) = self.history.last().cloned() {
                    self.input = text;
                    self.cursor = self.input.chars().count();
                    self.notice("Last prompt restored. Press Enter to send.");
                } else {
                    self.notice("No prompt to retry.");
                }
            }
            "/pet" => self.notice("The six multi-agent cats are always visible in the left sidebar and animate automatically."),
            "/billing" | "/topup" | "/subscription" => self.notice("Billing is hidden in EXELYN AGENT."),
            "/setup" => self.notice("Run `exelyn setup` in a terminal, or use Settings in the web dashboard."),
            "/update" => self.notice("Update with the installer from https://github.com/EXELYN404/exelyn-ai-agent."),
            "/theme" | "/skin" | "/theme-info" | "/density" | "/details" | "/focus" | "/battery" | "/indicator" | "/statusbar" | "/timestamps" | "/mouse" | "/redraw" => {
                self.notice("EXELYN uses the Graphite/Cyan theme. This display control is not yet wired.");
            }
            "/personality" => {
                if rest.is_empty() {
                    let config = self.runtime.config().await;
                    self.notice(format!("Personality: {}", config.system_prompt.unwrap_or_else(|| "default EXELYN identity".into())));
                } else {
                    match self.runtime.set_system_prompt(Some(rest.to_string())).await {
                        Ok(()) => self.notice("Personality updated."),
                        Err(error) => self.error(error.to_string()),
                    }
                }
            }
            "/yolo" => {
                self.runtime.set_approval_mode(ApprovalMode::Off).await;
                self.approval_mode = ApprovalMode::Off;
                self.notice("Approval mode is now off. Tool mutations run without prompts.");
            }
            "/wake" => {
                self.runtime.set_sleeping(false).await;
                self.notice("Proactive daemon awake.");
            }
            "/reload" => match self.runtime.reload_config().await {
                Ok(()) => self.notice("Configuration reloaded."),
                Err(error) => self.error(error.to_string()),
            },
            "/title" => {
                if rest.is_empty() {
                    self.notice("Usage: /title <session title>");
                } else {
                    match self.runtime.set_session_title(&self.session_id, rest).await {
                        Ok(()) => {
                            self.sessions = self.runtime.sessions.list().unwrap_or_default();
                            self.notice("Session title updated.");
                        }
                        Err(error) => self.error(error.to_string()),
                    }
                }
            }
            "/prompt" => {
                let config = self.runtime.config().await;
                self.notice(config.system_prompt.unwrap_or_else(|| "EXELYN AGENT default system prompt is active.".into()));
            }
            "/journey" | "/replay" | "/replay-diff" => {
                let list = self.sessions.iter().take(20).map(|session| format!("{}  {}", &session.id[..8.min(session.id.len())], session.title)).collect::<Vec<_>>().join("\n");
                self.notice(if list.is_empty() { "No session journey yet.".into() } else { list });
            }
            "/mem" | "/heapdump" | "/debug" | "/terminal-setup" => {
                let config = self.runtime.config().await;
                let memory = self.runtime.memory.stats().map(|stats| format!("{} entries · {} bytes", stats.entries, stats.bytes)).unwrap_or_else(|error| error.to_string());
                self.notice(format!("Memory  {memory}\nProvider {}\nModel   {}\nWorkspace {}\nTerminal TERM={} COLORTERM={}", config.provider.label(), if config.model.is_empty() { "(not selected)" } else { &config.model }, config.workdir().display(), std::env::var("TERM").unwrap_or_else(|_| "unknown".into()), std::env::var("COLORTERM").unwrap_or_else(|_| "unknown".into())));
            }
            "/fortune" => {
                let lines = ["Ship small, verify often.", "The tool is only as good as its rollback.", "A clear prompt is a good commit message.", "Read the diff before you trust the summary.", "Cats approve this build."];
                let index = (self.cat_tick as usize) % lines.len();
                self.notice(lines[index]);
            }
            "/compress" | "/reasoning" | "/fast" | "/busy" | "/verbose" | "/image" | "/browser" | "/plugins" | "/connectors" | "/copy" | "/paste" | "/queue" | "/steer" | "/btw" | "/bg" | "/widgets-reload" => {
                self.notice(format!("{command} is in the full command catalogue; its Rust handler is pending."));
            }
            other => self.error(format!("Unknown command {other}. Try /help.")),
        }
    }

    async fn handle_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        if let Some(approval) = &self.approval {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    let id = approval.id.clone();
                    self.runtime.approvals.resolve(&id, true).await;
                    self.approval = None;
                    self.approval_answered = Some(true);
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    let id = approval.id.clone();
                    self.runtime.approvals.resolve(&id, false).await;
                    self.approval = None;
                    self.approval_answered = Some(false);
                }
                _ => {}
            }
            return;
        }

        let matches = slash_matches(&self.input);
        if !matches.is_empty() {
            let selected = self.slash_index.min(matches.len() - 1);
            match key.code {
                KeyCode::Tab | KeyCode::Down => {
                    self.slash_index = (selected + 1) % matches.len();
                    self.input = matches[self.slash_index].0.to_string();
                    self.cursor = self.input.chars().count();
                    return;
                }
                KeyCode::Up => {
                    self.slash_index = if selected == 0 {
                        matches.len() - 1
                    } else {
                        selected - 1
                    };
                    self.input = matches[self.slash_index].0.to_string();
                    self.cursor = self.input.chars().count();
                    return;
                }
                KeyCode::Enter if self.input != matches[selected].0 => {
                    self.input = matches[selected].0.to_string();
                    self.cursor = self.input.chars().count();
                    self.slash_index = 0;
                    Box::pin(self.submit()).await;
                    return;
                }
                _ => {}
            }
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('c') | KeyCode::Char('q') => self.quit = true,
                KeyCode::Char('n') => {
                    if let Ok(session) = self.runtime.sessions.create("New session") {
                        self.session_id = session.id;
                        self.blocks.clear();
                        self.sessions = self.runtime.sessions.list().unwrap_or_default();
                    }
                }
                KeyCode::Char('l') => {
                    self.blocks.clear();
                    self.scroll = 0;
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Enter => self.submit().await,
            KeyCode::Tab => {
                if let Some(completed) = complete_slash(&self.input) {
                    self.input = completed;
                    self.cursor = self.input.chars().count();
                }
            }
            KeyCode::Backspace => {
                if self.cursor > 0 {
                    let index = byte_index(&self.input, self.cursor - 1);
                    self.input.remove(index);
                    self.cursor -= 1;
                    self.slash_index = 0;
                }
            }
            KeyCode::Delete => {
                if self.cursor < self.input.chars().count() {
                    let index = byte_index(&self.input, self.cursor);
                    self.input.remove(index);
                }
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => {
                if self.cursor < self.input.chars().count() {
                    self.cursor += 1;
                }
            }
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.input.chars().count(),
            KeyCode::Up => {
                if self.history.is_empty() {
                    self.scroll = self.scroll.saturating_sub(3);
                    self.auto_scroll = false;
                } else {
                    let index = self
                        .history_index
                        .map(|i| i.saturating_sub(1))
                        .unwrap_or(self.history.len() - 1);
                    self.history_index = Some(index);
                    self.input = self.history[index].clone();
                    self.cursor = self.input.chars().count();
                }
            }
            KeyCode::Down => {
                if let Some(index) = self.history_index {
                    if index + 1 < self.history.len() {
                        self.history_index = Some(index + 1);
                        self.input = self.history[index + 1].clone();
                    } else {
                        self.history_index = None;
                        self.input.clear();
                    }
                    self.cursor = self.input.chars().count();
                } else {
                    self.scroll = self.scroll.saturating_add(3);
                    self.auto_scroll = false;
                }
            }
            KeyCode::PageUp => {
                self.scroll = self.scroll.saturating_sub(10);
                self.auto_scroll = false;
            }
            KeyCode::PageDown => {
                self.scroll = self.scroll.saturating_add(10);
                self.auto_scroll = false;
            }
            KeyCode::Char(c) => {
                let index = byte_index(&self.input, self.cursor);
                self.input.insert(index, c);
                self.cursor += 1;
                self.slash_index = 0;
            }
            _ => {}
        }
    }
}

fn byte_index(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

fn slash_matches(input: &str) -> Vec<(&'static str, &'static str)> {
    if !input.starts_with('/') || input.chars().any(char::is_whitespace) {
        return Vec::new();
    }
    SLASHES
        .iter()
        .copied()
        .filter(|(name, _)| name.starts_with(input))
        .collect()
}

fn complete_slash(input: &str) -> Option<String> {
    let matches = slash_matches(input);
    if matches.len() == 1 {
        Some(matches[0].0.to_string())
    } else {
        None
    }
}

pub async fn run_with(
    runtime: Arc<Runtime>,
    rx: mpsc::UnboundedReceiver<AgentEvent>,
) -> Result<()> {
    let sessions = runtime.sessions.list().unwrap_or_default();
    let session_id = sessions
        .first()
        .map(|session| session.id.clone())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let mut app = App::new(runtime, rx, session_id, sessions);
    app.refresh_header().await;
    if let Some(session) = app.runtime.sessions.load(&app.session_id).ok().flatten() {
        app.load_session(&session);
    }

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let result = event_loop(&mut terminal, &mut app).await;
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    result
}

async fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<()> {
    let mut events = EventStream::new();
    let mut tick = tokio::time::interval(Duration::from_millis(120));
    loop {
        terminal.draw(|frame| draw(frame, app))?;
        if app.quit {
            break;
        }
        tokio::select! {
            maybe = events.next() => {
                if let Some(Ok(Event::Key(key))) = maybe {
                    app.handle_key(key).await;
                }
            }
            maybe = app.rx.recv() => {
                if let Some(event) = maybe {
                    app.handle_event(event);
                }
            }
            _ = tick.tick() => {
                app.cat_tick = app.cat_tick.wrapping_add(1);
            }
        }
    }
    Ok(())
}

fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    frame.render_widget(
        UiBlock::default().style(Style::default().bg(BG).fg(TEXT)),
        area,
    );
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(8),
            Constraint::Length(1),
            Constraint::Length(5),
        ])
        .split(area);

    draw_header(frame, app, rows[0]);

    let wide = area.width >= 108;
    let columns = if wide {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(29),
                Constraint::Min(40),
                Constraint::Length(27),
            ])
            .split(rows[1])
    } else {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(25), Constraint::Min(30)])
            .split(rows[1])
    };
    draw_sidebar(frame, app, columns[0]);
    draw_transcript(frame, app, columns[1]);
    if wide {
        draw_agents(frame, app, columns[2]);
    }
    draw_status(frame, app, rows[2]);
    draw_input(frame, app, rows[3]);
    draw_slash_menu(frame, app, area);

    if app.approval.is_some() {
        draw_approval(frame, app, area);
    }
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let model = if app.model.chars().count() > 42 {
        format!("{}…", app.model.chars().take(41).collect::<String>())
    } else {
        app.model.clone()
    };
    let left = Line::from(vec![
        Span::styled(
            " EXELYN ",
            Style::default()
                .fg(BG)
                .bg(CYAN)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "AGENT",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ·  ", Style::default().fg(BORDER)),
        Span::styled(app.provider.clone(), Style::default().fg(EMERALD)),
        Span::styled("  ·  ", Style::default().fg(BORDER)),
        Span::styled(model, Style::default().fg(TEXT)),
    ]);
    let right = Line::from(vec![
        Span::styled(
            format!("{}  ", app.approval_mode),
            Style::default().fg(MUTED),
        ),
        Span::styled("approvals", Style::default().fg(BORDER)),
    ]);
    let width = area.width as usize;
    let left_len = left.width();
    let right_len = right.width();
    let gap = width.saturating_sub(left_len + right_len + 2);
    let mut spans = left.spans;
    spans.push(Span::raw(" ".repeat(gap)));
    spans.extend(right.spans);
    let line = Line::from(spans);
    frame.render_widget(
        Paragraph::new(Text::from(vec![line, Line::from("")])).style(Style::default().bg(PANEL)),
        area,
    );
}

const CAT_ROLES: [(&str, Color); 6] = [
    ("lead", TEXT),
    ("architect", CYAN),
    ("frontend", VIOLET),
    ("backend", EMERALD),
    ("researcher", Color::Rgb(56, 189, 248)),
    ("qa", AMBER),
];

fn cat_name(role: &str) -> &'static str {
    match role {
        "lead" => "lead",
        "architect" => "architect",
        "frontend" => "frontend",
        "backend" => "backend",
        "researcher" => "researcher",
        "qa" => "qa",
        _ => "agent",
    }
}

fn cat_art(role: &str, frame: usize, line: usize) -> &'static str {
    let face = match (role, frame) {
        ("lead", 0) => "( o.o )",
        ("lead", _) => "( -.- )",
        ("architect", 0) => "( ^.^ )",
        ("architect", _) => "( -.- )",
        ("frontend", 0) => "( o.O )",
        ("frontend", _) => "( O.o )",
        ("backend", 0) => "( o_o )",
        ("backend", _) => "( -_- )",
        ("researcher", 0) => "( @.@ )",
        ("researcher", _) => "( o.@ )",
        ("qa", 0) => "( x.x )",
        ("qa", _) => "( X.x )",
        _ => "( o.o )",
    };
    match line {
        0 => " /\\_/\\ ",
        1 => face,
        _ => {
            if frame == 0 {
                " > ^ < "
            } else {
                " ~^~^~ "
            }
        }
    }
}

fn draw_sidebar(frame: &mut Frame, app: &App, area: Rect) {
    let block = UiBlock::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(PANEL))
        .title(Span::styled(" sessions ", Style::default().fg(MUTED)));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut items = Vec::new();
    items.push(Line::from(Span::styled(
        "NEW SESSION  ^N",
        Style::default().fg(CYAN).add_modifier(Modifier::BOLD),
    )));
    items.push(Line::from(""));
    for (index, session) in app.sessions.iter().take(8).enumerate() {
        let selected = session.id == app.session_id;
        let marker = if selected { "▸" } else { " " };
        let title = if session.title.chars().count() > 20 {
            format!("{}…", session.title.chars().take(19).collect::<String>())
        } else {
            session.title.clone()
        };
        items.push(Line::from(vec![
            Span::styled(format!("{marker} "), Style::default().fg(CYAN)),
            Span::styled(
                format!("{title:<21}"),
                Style::default().fg(if selected { TEXT } else { MUTED }),
            ),
            Span::styled(format!("{}", session.messages), Style::default().fg(BORDER)),
        ]));
        if index == 7 && app.sessions.len() > 8 {
            break;
        }
    }
    if app.sessions.is_empty() {
        items.push(Line::from(Span::styled(
            "no sessions yet",
            Style::default().fg(MUTED),
        )));
    }
    items.push(Line::from(""));
    items.push(Line::from(Span::styled(
        "MULTI AGENT",
        Style::default().fg(MUTED),
    )));
    for pair in CAT_ROLES.chunks(2) {
        let mut names = Vec::new();
        for (role, color) in pair {
            names.push(Span::styled(
                format!("{:<11}", cat_name(role)),
                Style::default().fg(*color).add_modifier(Modifier::BOLD),
            ));
        }
        items.push(Line::from(names));
        for line in 0..3 {
            let mut art = Vec::new();
            for (role, color) in pair {
                let working = app
                    .agents
                    .values()
                    .any(|agent| agent.role == *role && agent.state != "idle" && !agent.done);
                let frame = if working {
                    (app.cat_tick / 2 % 2) as usize
                } else {
                    (app.cat_tick / 8 % 2) as usize
                };
                art.push(Span::styled(
                    format!("{:<11}", cat_art(role, frame, line)),
                    Style::default().fg(*color),
                ));
            }
            items.push(Line::from(art));
        }
    }
    items.push(Line::from(""));
    items.push(Line::from(Span::styled(
        "WORKSPACE",
        Style::default().fg(MUTED),
    )));
    let cwd = std::path::Path::new(&app.cwd)
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or(&app.cwd);
    items.push(Line::from(Span::styled(
        cwd.to_string(),
        Style::default().fg(TEXT),
    )));
    items.push(Line::from(""));
    items.push(Line::from(Span::styled(
        "SLASH",
        Style::default().fg(MUTED),
    )));
    for (name, _) in SLASHES.iter().take(6) {
        items.push(Line::from(Span::styled(*name, Style::default().fg(VIOLET))));
    }
    frame.render_widget(
        Paragraph::new(Text::from(items)).wrap(Wrap { trim: false }),
        inner,
    );
}

fn draw_agents(frame: &mut Frame, app: &App, area: Rect) {
    let block = UiBlock::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(PANEL))
        .title(Span::styled(" agents ", Style::default().fg(MUTED)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = Vec::new();
    for (id, row) in &app.agents {
        let color = if row.done {
            EMERALD
        } else if row.state == "tool" || row.state == "thinking" {
            CYAN
        } else {
            MUTED
        };
        let glyph = if row.done {
            "✓"
        } else if row.state == "idle" {
            "○"
        } else {
            "●"
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{glyph} "), Style::default().fg(color)),
            Span::styled(
                row.role.clone(),
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(vec![
            Span::styled("  ", Style::default()),
            Span::styled(short(id, 24), Style::default().fg(BORDER)),
        ]));
        if !row.detail.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("  ", Style::default()),
                Span::styled(short(&row.detail, 23), Style::default().fg(MUTED)),
            ]));
        }
        lines.push(Line::from(""));
    }
    if app.agents.len() == 1 {
        lines.push(Line::from(Span::styled(
            "No sub-agents yet.",
            Style::default().fg(MUTED),
        )));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Try /swarm <goal>",
            Style::default().fg(VIOLET),
        )));
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
        inner,
    );
}

fn draw_transcript(frame: &mut Frame, app: &mut App, area: Rect) {
    let block = UiBlock::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(BG))
        .title(Span::styled(" transcript ", Style::default().fg(MUTED)));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut lines: Vec<Line> = Vec::new();
    if app.blocks.is_empty() {
        for row in BANNER.lines() {
            lines.push(
                Line::from(Span::styled(
                    row,
                    Style::default().fg(CYAN).add_modifier(Modifier::BOLD),
                ))
                .alignment(Alignment::Center),
            );
        }
        lines.push(
            Line::from(Span::styled(
                "EXELYN404 · Messenger of the Digital Gods",
                Style::default().fg(MUTED),
            ))
            .alignment(Alignment::Center),
        );
        lines.push(Line::from(""));
        lines.push(
            Line::from(Span::styled(
                "Autonomous terminal + Telegram agent. Type a task, or /help.",
                Style::default().fg(MUTED),
            ))
            .alignment(Alignment::Center),
        );
        lines.push(Line::from(""));
    }
    for block in &app.blocks {
        match &block.kind {
            BlockKind::User { text } => {
                for (index, line) in text.lines().enumerate() {
                    if index == 0 {
                        lines.push(Line::from(vec![
                            Span::styled(
                                "› ",
                                Style::default().fg(CYAN).add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(
                                "you",
                                Style::default().fg(CYAN).add_modifier(Modifier::BOLD),
                            ),
                        ]));
                    }
                    lines.push(Line::from(Span::styled(
                        format!("  {line}"),
                        Style::default().fg(TEXT),
                    )));
                }
                lines.push(Line::from(""));
            }
            BlockKind::Assistant { agent, text } => {
                if agent != "main" && agent != "session" {
                    lines.push(Line::from(vec![
                        Span::styled("◆ ", Style::default().fg(VIOLET)),
                        Span::styled(
                            agent.clone(),
                            Style::default().fg(VIOLET).add_modifier(Modifier::BOLD),
                        ),
                    ]));
                }
                for line in text.lines() {
                    lines.push(Line::from(Span::styled(
                        line.to_string(),
                        Style::default().fg(TEXT),
                    )));
                }
                lines.push(Line::from(""));
            }
            BlockKind::Tool {
                agent,
                name,
                args,
                state,
                output,
                ..
            } => {
                let (glyph, color, label) = match state {
                    ToolState::Running => ("●", CYAN, "running"),
                    ToolState::Ok => ("✓", EMERALD, "done"),
                    ToolState::Failed => ("✗", RED, "failed"),
                    ToolState::Denied => ("⊘", AMBER, "denied"),
                };
                let arg = if name == "bash" {
                    serde_json::from_str::<serde_json::Value>(args)
                        .ok()
                        .and_then(|value| {
                            value
                                .get("command")
                                .and_then(|v| v.as_str())
                                .map(str::to_string)
                        })
                        .unwrap_or_else(|| args.clone())
                } else {
                    args.clone()
                };
                lines.push(Line::from(vec![
                    Span::styled(format!("╭─ {glyph} "), Style::default().fg(color)),
                    Span::styled(
                        name.clone(),
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!("  {label}"), Style::default().fg(MUTED)),
                ]));
                for line in arg.lines().take(4) {
                    lines.push(Line::from(vec![
                        Span::styled("│ ", Style::default().fg(BORDER)),
                        Span::styled(short(line, 100), Style::default().fg(TEXT)),
                    ]));
                }
                if !output.is_empty() {
                    for line in output.lines().take(6) {
                        lines.push(Line::from(vec![
                            Span::styled("│ ", Style::default().fg(BORDER)),
                            Span::styled(short(line, 100), Style::default().fg(MUTED)),
                        ]));
                    }
                }
                if !agent.is_empty() && agent != "main" {
                    lines.push(Line::from(Span::styled(
                        format!("╰─ {agent}"),
                        Style::default().fg(BORDER),
                    )));
                } else {
                    lines.push(Line::from(Span::styled("╰─", Style::default().fg(BORDER))));
                }
                lines.push(Line::from(""));
            }
            BlockKind::Error => {}
        }
    }
    if app.busy {
        lines.push(Line::from(Span::styled(
            "● working…",
            Style::default().fg(CYAN),
        )));
    }

    let total = lines.len() as u16;
    let view = inner.height;
    if app.auto_scroll || app.scroll == u16::MAX {
        app.scroll = total.saturating_sub(view);
    } else {
        app.scroll = app.scroll.min(total.saturating_sub(view));
    }
    let paragraph = Paragraph::new(Text::from(lines))
        .style(Style::default().bg(BG))
        .wrap(Wrap { trim: false })
        .scroll((app.scroll, 0));
    frame.render_widget(paragraph, inner);
}

fn draw_status(frame: &mut Frame, app: &App, area: Rect) {
    let mut spans = vec![
        Span::styled(
            if app.busy { " ● " } else { " ○ " },
            Style::default().fg(if app.busy { CYAN } else { EMERALD }),
        ),
        Span::styled(
            if app.busy { "working" } else { "ready" },
            Style::default().fg(MUTED),
        ),
        Span::styled(
            "   Enter send  ·  Tab complete  ·  ^N new  ·  ^C quit",
            Style::default().fg(BORDER),
        ),
    ];
    if let Some(approved) = app.approval_answered {
        spans.push(Span::styled(
            if approved {
                "   last approval: yes"
            } else {
                "   last approval: no"
            },
            Style::default().fg(if approved { EMERALD } else { AMBER }),
        ));
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(PANEL)),
        area,
    );
}

fn draw_input(frame: &mut Frame, app: &mut App, area: Rect) {
    let hint = if app.input.starts_with('/') {
        let count = slash_matches(&app.input).len();
        if count == 0 {
            "no matching command".into()
        } else {
            format!("{count} commands · Tab insert · ↑↓ select")
        }
    } else {
        "Enter to send".into()
    };
    let block = UiBlock::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if app.busy { MUTED } else { CYAN }))
        .style(Style::default().bg(PANEL))
        .title(Span::styled(" prompt ", Style::default().fg(MUTED)))
        .title_bottom(Line::from(Span::styled(
            format!(" {hint} "),
            Style::default().fg(BORDER),
        )));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let prompt = if app.busy { "… " } else { "› " };
    let text = Text::from(Line::from(vec![
        Span::styled(
            prompt,
            Style::default().fg(CYAN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(app.input.clone(), Style::default().fg(TEXT)),
    ]));
    frame.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
    let cursor_col = inner.x + prompt.chars().count() as u16 + app.cursor as u16;
    let cursor_row = inner.y + (cursor_col.saturating_sub(inner.x) / inner.width.max(1));
    let x = inner.x + (cursor_col.saturating_sub(inner.x) % inner.width.max(1));
    frame.set_cursor_position(Position::new(
        x.min(inner.right().saturating_sub(1)),
        cursor_row.min(inner.bottom().saturating_sub(1)),
    ));
}

fn draw_slash_menu(frame: &mut Frame, app: &App, area: Rect) {
    let matches = slash_matches(&app.input);
    if matches.is_empty() {
        return;
    }
    let visible = matches.len().min(10);
    let width = area.width.saturating_sub(8).clamp(36, 84);
    let height = visible as u16 + 2;
    let rect = Rect::new(
        area.x + (area.width.saturating_sub(width)) / 2,
        area.bottom().saturating_sub(6 + height).max(area.y),
        width,
        height,
    );
    frame.render_widget(Clear, rect);
    let block = UiBlock::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(PANEL))
        .title(Span::styled(
            " commands · ↑↓ select · Tab insert ",
            Style::default().fg(MUTED),
        ));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let selected = app.slash_index.min(matches.len() - 1);
    let start = selected.saturating_sub(visible.saturating_sub(1));
    let lines = matches
        .iter()
        .skip(start)
        .take(visible)
        .enumerate()
        .map(|(offset, (name, description))| {
            let active = start + offset == selected;
            let style = if active {
                Style::default().fg(TEXT).bg(BORDER)
            } else {
                Style::default().fg(MUTED)
            };
            Line::from(vec![
                Span::styled(if active { "› " } else { "  " }, Style::default().fg(CYAN)),
                Span::styled(
                    format!("{name:<12}"),
                    style.fg(if active { CYAN } else { VIOLET }),
                ),
                Span::styled(short(description, width as usize - 18), style),
            ])
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(Text::from(lines)), inner);
}

fn draw_approval(frame: &mut Frame, app: &App, area: Rect) {
    let Some(approval) = &app.approval else {
        return;
    };
    let width = area.width.saturating_sub(8).clamp(40, 78);
    let height = 12.min(area.height.saturating_sub(2));
    let rect = Rect::new(
        area.x + (area.width.saturating_sub(width)) / 2,
        area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, rect);
    let block = UiBlock::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(AMBER))
        .style(Style::default().bg(PANEL))
        .title(Span::styled(
            " approval required ",
            Style::default().fg(AMBER).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let lines = vec![
        Line::from(vec![
            Span::styled("tool  ", Style::default().fg(MUTED)),
            Span::styled(
                approval.tool.clone(),
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("agent ", Style::default().fg(MUTED)),
            Span::styled(approval.agent.clone(), Style::default().fg(VIOLET)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            short(&approval.command, width as usize - 4),
            Style::default().fg(TEXT),
        )),
        Line::from(""),
        Line::from(Span::styled(
            short(&approval.reason, width as usize - 4),
            Style::default().fg(MUTED),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                "[y] approve",
                Style::default().fg(EMERALD).add_modifier(Modifier::BOLD),
            ),
            Span::styled("    ", Style::default()),
            Span::styled(
                "[n] deny",
                Style::default().fg(RED).add_modifier(Modifier::BOLD),
            ),
        ]),
    ];
    frame.render_widget(
        Paragraph::new(Text::from(lines)).wrap(Wrap { trim: true }),
        inner,
    );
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

fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!(
            "{}…",
            text.chars().take(max.saturating_sub(1)).collect::<String>()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_completion_only_completes_unique_prefixes() {
        assert_eq!(complete_slash("/hel"), Some("/help".into()));
        assert_eq!(complete_slash("/zzz"), None);
        assert_eq!(complete_slash("/help now"), None);
    }

    #[test]
    fn cat_panel_covers_the_six_multi_agent_roles() {
        assert_eq!(CAT_ROLES.len(), 6);
        assert_eq!(cat_art("lead", 0, 0), " /\\_/\\ ");
        assert_ne!(cat_art("lead", 0, 1), cat_art("lead", 1, 1));
    }

    #[test]
    fn slash_menu_exposes_every_command() {
        assert_eq!(slash_matches("/").len(), SLASHES.len());
        assert!(slash_matches("/cap")
            .iter()
            .any(|(name, _)| *name == "/capsule"));
        assert!(slash_matches("/model ").is_empty());
    }

    #[test]
    fn short_respects_width() {
        assert!(short("abcdefgh", 5).chars().count() <= 5);
    }
}
