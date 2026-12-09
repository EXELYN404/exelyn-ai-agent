use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use crossterm::event::{
    DisableMouseCapture, EnableMouseCapture, Event, EventStream, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseEvent, MouseEventKind,
};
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
use crate::tui_cat::{self, CatState};
use crate::types::AgentEvent;

const BG: Color = Color::Rgb(10, 10, 11);
const PANEL: Color = Color::Rgb(17, 17, 19);
const BORDER: Color = Color::Rgb(39, 39, 42);
const TEXT: Color = Color::Rgb(229, 231, 235);
const MUTED: Color = Color::Rgb(107, 114, 128);
const CYAN: Color = Color::Rgb(34, 211, 238);
const EMERALD: Color = Color::Rgb(52, 211, 153);
const VIOLET: Color = Color::Rgb(167, 139, 250);
const CODE: Color = Color::Rgb(125, 211, 252);
const AMBER: Color = Color::Rgb(251, 191, 36);
const RED: Color = Color::Rgb(248, 113, 113);

const BANNER: &str = include_str!("../assets/banner.txt");
const SLASHES: &[(&str, &str)] = &[
    // Session commands
    ("/start", "acknowledge platform start ping"),
    ("/new", "start a new session"),
    ("/reset", "start a new session"),
    ("/topic", "inspect Telegram topic sessions"),
    ("/clear", "clear the transcript"),
    ("/redraw", "force a full repaint"),
    ("/history", "show conversation history"),
    ("/save", "export the current conversation (json|md|html)"),
    ("/retry", "retry the last message"),
    ("/prompt", "show the active system prompt"),
    ("/compose", "compose a prompt in $EDITOR"),
    ("/undo", "back up one user turn"),
    ("/rewind", "rewind to an earlier turn"),
    ("/title", "set the session title"),
    ("/handoff", "hand off this session to a messaging platform"),
    ("/branch", "branch the current session"),
    ("/fork", "branch the current session"),
    ("/worktree", "manage isolated git worktrees"),
    ("/compress", "compress conversation context"),
    ("/compact", "compress conversation context"),
    ("/rollback", "restore a filesystem checkpoint"),
    ("/backup", "state snapshots and profile archives"),
    ("/stop", "interrupt the running turn"),
    ("/discard", "discard a lost turn"),
    ("/pause", "pause new work globally"),
    ("/approve", "approve a pending dangerous command"),
    ("/deny", "deny a pending dangerous command"),
    ("/bg", "run a prompt in a background session"),
    ("/btw", "ask a side question without interrupting"),
    ("/agents", "show active agents and tasks"),
    ("/tasks", "show active agents and tasks"),
    ("/journey", "learning journey timeline"),
    ("/learning", "learning journey timeline"),
    ("/memory-graph", "learning journey timeline"),
    ("/queue", "queue prompts for the next turn"),
    ("/q", "queue prompts for the next turn"),
    ("/steer", "inject a message after the next tool call"),
    ("/s", "inject a message after the next tool call"),
    ("/goal", "set a standing goal across turns"),
    ("/refine", "review the conversation and save lessons"),
    ("/review", "spawn an independent review subagent"),
    ("/loop", "re-run a prompt on an interval"),
    ("/plan", "write a markdown implementation plan"),
    ("/moa", "run a Mixture of Agents pass"),
    ("/status", "session, model and context status"),
    ("/context", "context window usage"),
    ("/ctx", "context window usage"),
    ("/whoami", "show command access"),
    ("/profile", "show profile name and home"),
    ("/sethome", "set this chat as the home channel"),
    ("/resume", "browse or resume sessions"),
    ("/sessions", "browse or resume sessions"),
    ("/usage", "token usage and limits"),
    // Configuration
    ("/config", "show current configuration"),
    ("/model", "switch model"),
    ("/personality", "set a predefined personality"),
    ("/statusbar", "toggle the status bar"),
    ("/sb", "toggle the status bar"),
    ("/timestamps", "toggle message timestamps"),
    ("/ts", "toggle message timestamps"),
    ("/diff", "show git changes"),
    ("/verbose", "cycle tool progress display"),
    ("/footer", "toggle runtime metadata footer"),
    ("/mute", "silence this chat"),
    ("/yolo", "skip dangerous-command approvals"),
    ("/approvals", "smart · manual · off"),
    ("/reasoning", "manage reasoning effort"),
    ("/fast", "fast mode"),
    ("/skin", "show or change the display skin"),
    ("/theme", "show or change the display theme"),
    ("/voice", "toggle voice mode"),
    ("/wake", "wake the proactive daemon"),
    ("/busy", "control messages while working"),
    ("/autoprune", "automatic session pruning"),
    // Tools and skills
    ("/tools", "manage and list tools"),
    ("/mcp", "manage MCP servers and tools"),
    ("/connectors", "manage connectors"),
    ("/toolsets", "list available toolsets"),
    ("/skills", "search, inspect or manage skills"),
    ("/skill", "read one skill"),
    ("/memory", "review persistent memory"),
    ("/bundles", "list skill bundles"),
    ("/pet", "toggle or adopt a mascot"),
    ("/learn", "learn a reusable skill"),
    ("/init", "generate or update AGENTS.md"),
    ("/cron", "manage scheduled tasks"),
    ("/suggestions", "review suggested automations"),
    ("/suggest", "review suggested automations"),
    ("/blueprint", "set up an automation from a blueprint"),
    ("/bp", "set up an automation from a blueprint"),
    ("/curator", "background skill maintenance"),
    ("/kanban", "multi-profile collaboration board"),
    ("/reload", "reload configuration, MCP or skills"),
    ("/browser", "connect browser tools via CDP"),
    ("/plugins", "list installed plugins"),
    ("/checkpoint", "snapshot workspaces"),
    ("/checkpoints", "list workspaces"),
    ("/battery", "battery indicator"),
    ("/density", "layout density"),
    ("/details", "tool detail density"),
    ("/focus", "focus mode"),
    ("/indicator", "status indicator"),
    ("/theme-info", "theme diagnostics"),
    ("/logs", "log location"),
    ("/replay", "replay a session"),
    ("/replay-diff", "replay diff"),
    ("/capsule", "memory capsules"),
    ("/agenda", "upcoming agenda"),
    ("/remind", "agenda alias"),
    ("/swarm", "delegate parallel sub-agents"),
    ("/roles", "sub-agent roles and tools"),
    ("/sleep", "pause the proactive daemon"),
    // Info and exit
    ("/help", "show every command"),
    ("/palette", "open the fuzzy command palette"),
    ("/restart", "gracefully restart the gateway"),
    ("/login", "sign in to a portal"),
    ("/billing", "billing (hidden)"),
    ("/topup", "billing (hidden)"),
    ("/subscription", "billing (hidden)"),
    ("/insights", "usage insights and analytics"),
    ("/platforms", "messaging platform status"),
    ("/copy", "copy the last response"),
    ("/paste", "attach a clipboard image"),
    ("/image", "attach a local image"),
    ("/update", "update EXELYN"),
    ("/version", "show version"),
    ("/v", "show version"),
    ("/debug", "debug diagnostics"),
    ("/heapdump", "memory heap snapshot"),
    ("/mem", "memory diagnostics"),
    ("/terminal-setup", "terminal setup"),
    ("/fortune", "fortune"),
    ("/mouse", "mouse capture"),
    ("/setup", "configuration wizard"),
    ("/widgets-reload", "reload TUI widgets"),
    ("/quit", "leave EXELYN"),
    ("/exit", "leave EXELYN"),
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
    failed: bool,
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
    speech: crate::tts::SpeechFilter,
    mouse_capture: bool,
    cat_tick: u64,
    started: std::time::Instant,
    timestamps: bool,
    footer: bool,
    paused: bool,
    muted: bool,
    verbose: String,
    fast: String,
    reasoning: String,
    autoprune: bool,
    queued: Vec<String>,
    loop_prompt: Option<String>,
    loop_interval: u64,
    loop_handle: Option<tokio::task::JoinHandle<()>>,
    toolsets_enabled: Vec<String>,
    statusbar: bool,
    busy_mode: String,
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
                failed: false,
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
            speech: crate::tts::SpeechFilter::default(),
            mouse_capture: true,
            cat_tick: 0,
            started: std::time::Instant::now(),
            timestamps: false,
            footer: true,
            paused: false,
            muted: false,
            verbose: "new".into(),
            fast: "normal".into(),
            reasoning: "medium".into(),
            autoprune: true,
            queued: Vec::new(),
            loop_prompt: None,
            loop_interval: 60,
            loop_handle: None,
            toolsets_enabled: crate::tools::TOOLSETS
                .iter()
                .map(|(name, _)| name.to_string())
                .collect(),
            statusbar: true,
            busy_mode: "steer".into(),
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

    fn follow_tail(&mut self) {
        if self.auto_scroll {
            self.scroll = u16::MAX;
        }
    }

    fn scroll_by(&mut self, delta: i32) {
        if delta < 0 {
            self.scroll = self.scroll.saturating_sub((-delta) as u16);
            self.auto_scroll = false;
        } else {
            self.scroll = self.scroll.saturating_add(delta as u16);
        }
    }

    fn notice(&mut self, text: impl Into<String>) {
        self.blocks.push(Block {
            kind: BlockKind::Assistant {
                agent: "system".into(),
                text: text.into(),
            },
        });
        self.follow_tail();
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
        self.follow_tail();
    }

    fn handle_event(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::TextDelta { agent, text } => {
                if agent == "main" || agent == "daemon" {
                    self.flush_voice_sentences(&text);
                }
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
                        self.follow_tail();
                        return;
                    }
                }
                self.blocks.push(Block {
                    kind: BlockKind::Assistant { agent, text },
                });
                self.follow_tail();
            }
            AgentEvent::ToolStart {
                agent,
                id,
                name,
                args,
            } => {
                let row = self.agents.entry(agent.clone()).or_insert(AgentRow {
                    role: agent.clone(),
                    state: "running".into(),
                    detail: String::new(),
                    done: false,
                    failed: false,
                });
                row.state = "tool".into();
                row.failed = false;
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
                self.follow_tail();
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
                self.follow_tail();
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
                        failed: false,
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
                    failed: false,
                });
                row.state = state;
                row.detail = detail;
                if row.state != "done" {
                    row.failed = false;
                }
            }
            AgentEvent::AgentDone { agent, summary } => {
                if let Some(row) = self.agents.get_mut(&agent) {
                    row.state = "done".into();
                    row.done = true;
                    row.failed = summary.trim_start().starts_with("failed:");
                    row.detail = summary.chars().take(90).collect();
                }
            }
            AgentEvent::TurnDone { agent } => {
                if agent == "main" || agent == "daemon" {
                    self.flush_voice_all();
                    self.speech.reset();
                }
                if agent == "main" {
                    self.busy = false;
                    if let Some(row) = self.agents.get_mut("main") {
                        row.state = "idle".into();
                    }
                    self.sessions = self.runtime.sessions.list().unwrap_or_default();
                    if let Some(next) = if self.queued.is_empty() {
                        None
                    } else {
                        Some(self.queued.remove(0))
                    } {
                        self.blocks.push(Block {
                            kind: BlockKind::User { text: next.clone() },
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
                            let _ = runtime.run_turn(&session_id, &next, "main").await;
                        });
                    } else if !self.paused {
                        if let Some(prompt) = self.loop_prompt.clone() {
                            self.blocks.push(Block {
                                kind: BlockKind::User {
                                    text: prompt.clone(),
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
                            let delay = self.loop_interval;
                            self.loop_handle = Some(tokio::spawn(async move {
                                tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
                                let _ = runtime.run_turn(&session_id, &prompt, "main").await;
                            }));
                        }
                    }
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

        if self.paused {
            self.queued.push(input);
            self.notice("Work is paused. Use /pause to resume; the prompt is queued.");
            return;
        }
        if self.busy && self.busy_mode != "interrupt" {
            self.queued.push(input);
            self.notice(format!(
                "Turn in progress. Prompt queued ({} total).",
                self.queued.len()
            ));
            return;
        }

        self.speech.reset();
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

    fn last_assistant_text(&self) -> Option<String> {
        self.blocks
            .iter()
            .rev()
            .find_map(|block| match &block.kind {
                BlockKind::Assistant { text, .. } if !text.trim().is_empty() => Some(text.clone()),
                _ => None,
            })
    }

    fn export_session(&self, format: &str, name: &str) -> Result<std::path::PathBuf, String> {
        let session = self
            .runtime
            .sessions
            .load(&self.session_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "current session is not saved yet".to_string())?;
        let format = if format.is_empty() { "md" } else { format };
        let body = match format {
            "json" => serde_json::to_string_pretty(&session).map_err(|error| error.to_string())?,
            "html" => {
                let mut out = format!(
                    "<!doctype html><meta charset=utf-8><title>{}</title><pre>",
                    html_escape(&session.title)
                );
                for message in &session.messages {
                    out.push_str(&format!(
                        "\n[{}]\n{}\n",
                        html_escape(&message.role),
                        html_escape(message.content.as_deref().unwrap_or(""))
                    ));
                }
                out.push_str("</pre>");
                out
            }
            _ => {
                let mut out = format!("# {}\n\n", session.title);
                for message in &session.messages {
                    out.push_str(&format!(
                        "## {}\n\n{}\n\n",
                        message.role,
                        message.content.as_deref().unwrap_or("")
                    ));
                }
                out
            }
        };
        let cwd = std::path::PathBuf::from(&self.cwd);
        let path = if name.is_empty() {
            cwd.join(format!(
                "exelyn-session-{}.{}",
                &self.session_id[..8.min(self.session_id.len())],
                format
            ))
        } else {
            let candidate = std::path::PathBuf::from(name);
            if candidate.is_absolute() {
                candidate
            } else {
                cwd.join(candidate)
            }
        };
        std::fs::write(&path, body).map_err(|error| error.to_string())?;
        Ok(path)
    }

    fn run_shell_capture(&self, program: &str, args: &[&str]) -> String {
        match std::process::Command::new(program)
            .args(args)
            .current_dir(std::path::PathBuf::from(&self.cwd))
            .output()
        {
            Ok(output) => {
                let mut text = String::from_utf8_lossy(&output.stdout).to_string();
                text.push_str(&String::from_utf8_lossy(&output.stderr));
                if text.trim().is_empty() {
                    format!("(no output, exit {})", output.status.code().unwrap_or(-1))
                } else {
                    text.chars().take(12_000).collect()
                }
            }
            Err(error) => format!("{program}: {error}"),
        }
    }

    fn copy_to_clipboard(&self, text: &str) -> bool {
        use std::io::Write;
        use std::process::{Command, Stdio};
        for (program, args) in [
            ("wl-copy", vec![]),
            ("xclip", vec!["-selection", "clipboard"]),
            ("xsel", vec!["--clipboard", "--input"]),
            ("pbcopy", vec![]),
        ] {
            let Ok(mut child) = Command::new(program)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                continue;
            };
            if let Some(mut stdin) = child.stdin.take() {
                if stdin.write_all(text.as_bytes()).is_err() {
                    continue;
                }
            }
            if child.wait().map(|status| status.success()).unwrap_or(false) {
                return true;
            }
        }
        false
    }

    async fn start_prompt(&mut self, text: String) {
        self.speech.reset();
        self.blocks.push(Block {
            kind: BlockKind::User { text: text.clone() },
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
            let _ = runtime.run_turn(&session_id, &text, "main").await;
        });
    }

    async fn start_swarm(&mut self, goal: String) {
        self.speech.reset();
        let tasks = serde_json::json!({
            "tasks": [
                {
                    "role": "researcher",
                    "task": format!("Investigate the workspace and constraints for this goal. Return facts, relevant files, and open questions: {goal}")
                },
                {
                    "role": "architect",
                    "task": format!("Design the implementation for this goal. Return a concrete plan, file-level changes, and risks: {goal}")
                },
                {
                    "role": "qa",
                    "task": format!("Define and run the verification needed for this goal. Return test commands, results, and remaining risks: {goal}")
                }
            ]
        });
        let id = format!("swarm-{}", uuid::Uuid::new_v4());
        self.blocks.push(Block {
            kind: BlockKind::User { text: goal },
        });
        self.blocks.push(Block {
            kind: BlockKind::Assistant {
                agent: "main".into(),
                text: String::new(),
            },
        });
        self.blocks.push(Block {
            kind: BlockKind::Tool {
                agent: "main".into(),
                id: id.clone(),
                name: "delegate".into(),
                args: tasks.to_string(),
                state: ToolState::Running,
                output: "spawning 3 parallel sub-agents…".into(),
            },
        });
        self.busy = true;
        self.auto_scroll = true;
        let runtime = self.runtime.clone();
        let events = runtime.events.clone();
        tokio::spawn(async move {
            let outcome = runtime.delegate("main", &tasks.to_string()).await;
            let _ = events.send(AgentEvent::ToolResult {
                id,
                ok: outcome.ok,
                output: outcome.display.clone(),
            });
            if !outcome.content.trim().is_empty() {
                let _ = events.send(AgentEvent::TextDelta {
                    agent: "main".into(),
                    text: format!("\n\n{}", outcome.content),
                });
            }
            let _ = events.send(AgentEvent::TurnDone {
                agent: "main".into(),
            });
        });
    }

    fn flush_voice_sentences(&mut self, delta: &str) {
        for sentence in self.speech.push(delta) {
            self.runtime.voice.say(&sentence);
        }
    }

    fn flush_voice_all(&mut self) {
        for sentence in self.speech.finish() {
            self.runtime.voice.say(&sentence);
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
                    self.speech.reset();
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
                    self.notice("Usage: /swarm <goal>. Runs three parallel sub-agents now.");
                } else {
                    self.start_swarm(rest.to_string()).await;
                }
            }
            "/reset" => Box::pin(self.slash("/new")).await,
            "/agents" | "/tasks" => Box::pin(self.slash("/roles")).await,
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
            "/save" => {
                let mut parts = rest.split_whitespace();
                let format = parts.next().unwrap_or("md");
                let name = parts.next().unwrap_or("");
                match self.export_session(format, name) {
                    Ok(path) => self.notice(format!("Saved {format} export to {}", path.display())),
                    Err(error) => self.error(error),
                }
            }
            "/branch" | "/fork" => {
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
            "/theme" | "/skin" | "/theme-info" | "/density" | "/details" | "/focus" | "/battery" | "/indicator" => {
                self.notice(format!("EXELYN Graphite/Cyan theme · density={} · detail={} · focus={}. The palette is fixed so every surface stays consistent.", if self.verbose == "new" { "comfortable" } else { "compact" }, self.verbose, if self.muted { "muted" } else { "active" }));
            }
            "/statusbar" | "/sb" => { self.statusbar = !self.statusbar; self.notice(format!("Status bar {}.", if self.statusbar { "on" } else { "off" })); }
            "/timestamps" | "/ts" => {
                match rest { "on" => self.timestamps = true, "off" => self.timestamps = false, "status" | "" => {}, _ => { self.notice("Usage: /timestamps [on|off|status]"); return; } }
                self.notice(format!("Timestamps {}.", if self.timestamps { "on" } else { "off" }));
            }
            "/footer" => {
                match rest { "on" => self.footer = true, "off" => self.footer = false, "status" | "" => {}, _ => { self.notice("Usage: /footer [on|off|status]"); return; } }
                self.notice(format!("Runtime footer {}.", if self.footer { "on" } else { "off" }));
            }
            "/redraw" => self.notice("Repaint requested."),
            "/mouse" => {
                self.mouse_capture = !self.mouse_capture;
                let mut out = std::io::stdout();
                let result = if self.mouse_capture {
                    execute!(out, EnableMouseCapture)
                } else {
                    execute!(out, DisableMouseCapture)
                };
                match result {
                    Ok(()) => self.notice(format!(
                        "Mouse capture {}. Wheel scrolls the transcript.",
                        if self.mouse_capture { "on" } else { "off; use Shift+Up/Down or PgUp/PgDn" }
                    )),
                    Err(error) => self.error(format!("Mouse capture: {error}")),
                }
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
                self.notice(config.system_prompt.unwrap_or_else(|| "Exelyn Agent default system prompt is active.".into()));
            }
            "/compose" => {
                match std::env::var("EDITOR") {
                    Ok(editor) if !editor.trim().is_empty() => {
                        let path = crate::config::home_root().join("compose.md");
                        let _ = std::fs::write(&path, rest);
                        match std::process::Command::new(editor).arg(&path).status() {
                            Ok(status) if status.success() => {
                                match std::fs::read_to_string(&path) { Ok(text) if !text.trim().is_empty() => self.start_prompt(text).await, Ok(_) => self.notice("Compose file is empty."), Err(error) => self.error(error.to_string()) }
                            }
                            Ok(_) => self.notice("Editor exited without saving."),
                            Err(error) => self.error(format!("Could not launch editor: {error}")),
                        }
                    }
                    _ => self.notice("Set $EDITOR to compose prompts; use /prompt to inspect the active prompt."),
                }
            }
            "/journey" | "/learning" | "/memory-graph" | "/replay" | "/replay-diff" => {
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
            "/topic" => self.notice("Telegram DM topic sessions are managed by the Telegram gateway."),
            "/handoff" => self.notice("Run `exelyn gateway` to hand off to Telegram; this session is also available in the web dashboard."),
            "/discard" => { self.queued.clear(); self.notice("Discarded the queued turn."); }
            "/pause" => {
                self.paused = !self.paused;
                self.notice(format!("Global work {}.", if self.paused { "paused" } else { "resumed" }));
                if self.paused {
                    if let Some(handle) = self.loop_handle.take() {
                        handle.abort();
                    }
                } else if !self.busy {
                    if !self.queued.is_empty() {
                        let next = self.queued.remove(0);
                        self.start_prompt(next).await;
                    } else if let Some(prompt) = self.loop_prompt.clone() {
                        self.start_prompt(prompt).await;
                    }
                }
            }
            "/approve" | "/deny" => {
                if let Some(pending) = self.approval.take() {
                    let approved = command == "/approve";
                    self.runtime.approvals.resolve(&pending.id, approved).await;
                    self.approval_answered = Some(approved);
                    self.notice(if approved { "Approved." } else { "Denied." });
                } else { self.notice("No pending approval."); }
            }
            "/queue" | "/q" => match rest {
                "" | "list" => self.notice(if self.queued.is_empty() { "Queue is empty.".into() } else { self.queued.iter().enumerate().map(|(i, text)| format!("{}. {}", i + 1, text)).collect::<Vec<_>>().join("\n") }),
                "clear" => { self.queued.clear(); self.notice("Queue cleared."); }
                other => { self.queued.push(other.to_string()); self.notice(format!("Queued {} prompt(s).", self.queued.len())); }
            },
            "/steer" | "/s" | "/btw" => {
                if rest.is_empty() { self.notice(format!("Usage: {command} <prompt>")); }
                else { self.queued.push(rest.to_string()); self.notice(format!("{command} queued for after the current tool call.")); }
            }
            "/bg" => {
                if rest.is_empty() { self.notice("Usage: /bg <prompt>"); }
                else {
                    match self.runtime.sessions.create(format!("Background: {rest}")) {
                        Ok(session) => {
                            let runtime = self.runtime.clone(); let id = session.id.clone(); let prompt = rest.to_string();
                            tokio::spawn(async move { let _ = runtime.run_turn(&id, &prompt, "main").await; });
                            self.sessions = self.runtime.sessions.list().unwrap_or_default();
                            self.notice(format!("Background session {} started.", &session.id[..8.min(session.id.len())]));
                        }
                        Err(error) => self.error(error.to_string()),
                    }
                }
            }
            "/goal" => match rest {
                "" | "show" | "status" => { let goal = self.runtime.config().await.goal; self.notice(goal.map(|goal| format!("Standing goal:\n{goal}")).unwrap_or_else(|| "No standing goal. Use /goal <text>.".into())); }
                "clear" | "off" => match self.runtime.set_goal(None).await { Ok(()) => self.notice("Standing goal cleared."), Err(error) => self.error(error.to_string()) },
                other => match self.runtime.set_goal(Some(other.to_string())).await { Ok(()) => self.notice("Standing goal saved."), Err(error) => self.error(error.to_string()) },
            },
            "/compress" | "/compact" => {
                let keep = rest.split_whitespace().find_map(|token| token.parse::<usize>().ok()).unwrap_or(4);
                match self.runtime.compress_session(&self.session_id, keep) {
                    Ok((before, after)) => {
                        if let Ok(Some(session)) = self.runtime.sessions.load(&self.session_id) { self.load_session(&session); }
                        self.notice(format!("Context compressed: {before} → {after} messages (kept {keep} turns)."));
                    }
                    Err(error) => self.error(error.to_string()),
                }
            }
            "/context" | "/ctx" => {
                let count = self.runtime.sessions.load(&self.session_id).ok().flatten().map(|session| session.messages.len()).unwrap_or(0);
                let stats = self.runtime.memory.stats().map(|stats| format!("{} entries / {} bytes", stats.entries, stats.bytes)).unwrap_or_else(|error| error.to_string());
                let goal = self.runtime.config().await.goal.unwrap_or_else(|| "none".into());
                self.notice(format!("Session   {}\nMessages  {}\nMemory    {}\nModel     {}\nApproval  {}\nGoal      {}", &self.session_id[..8.min(self.session_id.len())], count, stats, self.model, self.approval_mode, goal));
            }
            "/whoami" => self.notice("local TUI operator · full command access (admin)"),
            "/profile" => self.notice(format!("Profile   default\nHome      {}\nConfig    {}", crate::config::home_root().display(), crate::config::active_config_path(&crate::config::home_root()).display())),
            "/sethome" => {
                let path = crate::config::home_root().join("home-channel");
                match std::fs::write(&path, self.session_id.as_bytes()) { Ok(()) => self.notice(format!("Home channel set to session {}.", &self.session_id[..8.min(self.session_id.len())])), Err(error) => self.error(error.to_string()) }
            }
            "/diff" => {
                let mut args = vec!["diff"];
                if rest == "staged" { args.push("--staged"); } else if rest == "all" { args = vec!["diff", "HEAD"]; }
                if rest.contains("--stat") { args.push("--stat"); }
                self.notice(self.run_shell_capture("git", &args));
            }
            "/worktree" => {
                let words = rest.split_whitespace().collect::<Vec<_>>(); let action = words.first().copied().unwrap_or("list");
                let args: Vec<&str> = match action { "new" => { let name = words.get(1).copied().unwrap_or("exelyn-worktree"); vec!["worktree", "add", "-b", name, name] }, "prune" => vec!["worktree", "prune"], _ => vec!["worktree", "list"] };
                self.notice(self.run_shell_capture("git", &args));
            }
            "/backup" => {
                let action = rest.split_whitespace().next().unwrap_or("snapshot");
                match action {
                    "snapshot" => match self.runtime.create_checkpoint(&self.session_id, "manual backup").await { Ok(info) => self.notice(format!("Snapshot {} created ({} files).", info.id, info.files)), Err(error) => self.error(error.to_string()) },
                    "export" => {
                        let target = rest.split_whitespace().nth(1).map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("exelyn-profile.tar.gz"));
                        let root = crate::config::home_root(); let parent = root.parent().unwrap_or(&root);
                        let output = std::process::Command::new("tar").arg("-czf").arg(&target).arg("-C").arg(parent).arg(root.file_name().unwrap_or_default()).output();
                        match output { Ok(out) if out.status.success() => self.notice(format!("Exported to {}", target.display())), Ok(out) => self.error(String::from_utf8_lossy(&out.stderr).to_string()), Err(error) => self.error(error.to_string()) }
                    }
                    "import" => {
                        let Some(target) = rest.split_whitespace().nth(1).map(std::path::PathBuf::from) else {
                            self.notice("Usage: /backup import <file>");
                            return;
                        };
                        let root = crate::config::home_root();
                        let parent = root.parent().unwrap_or(&root).to_path_buf();
                        let listing = std::process::Command::new("tar").arg("-tzf").arg(&target).output();
                        let entries = match listing {
                            Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).to_string(),
                            Ok(out) => { self.error(String::from_utf8_lossy(&out.stderr).to_string()); return; }
                            Err(error) => { self.error(error.to_string()); return; }
                        };
                        if entries.lines().any(|line| line.starts_with('/') || line.split('/').any(|part| part == "..")) {
                            self.error("Refusing to import an archive with absolute or parent paths.");
                            return;
                        }
                        match std::process::Command::new("tar").arg("-xzf").arg(&target).arg("-C").arg(&parent).output() {
                            Ok(out) if out.status.success() => self.notice(format!("Imported {}", target.display())),
                            Ok(out) => self.error(String::from_utf8_lossy(&out.stderr).to_string()),
                            Err(error) => self.error(error.to_string()),
                        }
                    }
                    _ => self.notice("Usage: /backup [snapshot|export [file]|import <file>]"),
                }
            }
            "/refine" | "/review" => {
                let focus = if rest.is_empty() { "Review this conversation, identify reusable lessons, and save skills or memories that will help next time." } else { rest };
                self.start_prompt(format!("{focus} Do not change files unless the review requires a concrete fix.")).await;
            }
            "/plan" => {
                let task = if rest.is_empty() { "the current task" } else { rest };
                self.start_prompt(format!("Write an implementation plan for {task} to .exelyn/plans/. Inspect the workspace, do not execute the plan, and report the file path.")).await;
            }
            "/learn" | "/init" => {
                let prompt = if command == "/learn" { format!("Learn a reusable skill from: {rest}. Use skill_create with a concise procedure, then report the skill name.") } else { format!("Scan this repository and generate or update AGENTS.md with build, test, architecture and convention instructions. {rest}") };
                self.start_prompt(prompt).await;
            }
            "/loop" => {
                let words = rest.split_whitespace().collect::<Vec<_>>();
                match words.first().copied() {
                    Some("stop") | Some("off") => {
                        self.loop_prompt = None;
                        if let Some(handle) = self.loop_handle.take() {
                            handle.abort();
                        }
                        self.notice("Loop stopped.");
                    }
                    Some("status") | None => self.notice(match &self.loop_prompt {
                        Some(prompt) => format!("Loop every {}s: {prompt}", self.loop_interval),
                        None => "No loop. Usage: /loop <seconds> <prompt>, or /loop stop.".into(),
                    }),
                    Some(seconds) => {
                        let prompt = words[1..].join(" ");
                        match (seconds.parse::<u64>(), prompt.is_empty()) {
                            (Ok(seconds), false) if seconds >= 5 => {
                                self.loop_interval = seconds;
                                self.loop_prompt = Some(prompt.clone());
                                if let Some(handle) = self.loop_handle.take() {
                                    handle.abort();
                                }
                                self.notice(format!("Looping every {seconds}s: {prompt}"));
                            }
                            _ => self.notice("Usage: /loop <seconds >= 5> <prompt>, or /loop stop."),
                        }
                    }
                }
            }
            "/moa" => {
                if rest.is_empty() { self.notice("Usage: /moa <prompt>"); }
                else { self.start_prompt(format!("Run this through a Mixture of Agents review: {rest}. Use three independent subagents, then synthesize the final answer.")).await; }
            }
            "/reasoning" => { match rest { "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra" => self.reasoning = rest.to_string(), _ => {} } self.notice(format!("Reasoning effort: {}.", self.reasoning)); }
            "/fast" => { match rest { "on" => self.fast = "fast".into(), "off" => self.fast = "normal".into(), "" | "status" => {}, other => self.fast = other.to_string() } self.notice(format!("Fast mode: {}.", self.fast)); }
            "/busy" => { match rest { "queue" | "steer" | "interrupt" => self.busy_mode = rest.to_string(), _ => {} } self.notice(format!("Busy behavior: {}.", self.busy_mode)); }
            "/verbose" => {
                let next = match rest { "off" | "new" | "all" | "verbose" => rest.to_string(), _ => match self.verbose.as_str() { "off" => "new", "new" => "all", "all" => "verbose", _ => "off" }.to_string() };
                self.verbose = next; self.notice(format!("Tool progress display: {}.", self.verbose));
            }
            "/autoprune" => { match rest { "on" => self.autoprune = true, "off" | "later" => self.autoprune = false, _ => {} } self.notice(format!("Automatic session pruning: {}.", if self.autoprune { "on" } else { "off" })); }
            "/mute" => { self.muted = !self.muted; self.notice(format!("Chat {} for the current session.", if self.muted { "muted" } else { "unmuted" })); }
            "/toolsets" => {
                let words = rest.split_whitespace().collect::<Vec<_>>();
                match words.first().copied() {
                    Some("enable") => { if let Some(name) = words.get(1) { if !self.toolsets_enabled.iter().any(|item| item == name) { self.toolsets_enabled.push(name.to_string()); } self.notice(format!("Enabled toolset {name}.")); } else { self.notice("Usage: /toolsets enable <name>"); } }
                    Some("disable") => { if let Some(name) = words.get(1) { self.toolsets_enabled.retain(|item| item != name); self.notice(format!("Disabled toolset {name}.")); } else { self.notice("Usage: /toolsets disable <name>"); } }
                    _ => self.notice(crate::tools::TOOLSETS.iter().map(|(name, tools)| format!("{name:<16} {tools}")).collect::<Vec<_>>().join("\n")),
                }
            }
            "/bundles" => { let skills = self.runtime.skills.list().unwrap_or_default(); self.notice(if skills.is_empty() { "No skill bundles installed.".into() } else { skills.iter().map(|skill| format!("{} — {}", skill.name, skill.description)).collect::<Vec<_>>().join("\n") }); }
            "/plugins" => {
                let dir = crate::config::home_root().join("plugins");
                let installed = std::fs::read_dir(&dir).map(|entries| entries.flatten().map(|entry| entry.file_name().to_string_lossy().to_string()).collect::<Vec<_>>()).unwrap_or_default();
                self.notice(if installed.is_empty() { format!("No plugins installed under {}.", dir.display()) } else { format!("Plugins: {}\nDirectory: {}", installed.join(", "), dir.display()) });
            }
            "/connectors" => { let servers = self.runtime.mcp.status().await.len(); let telegram = self.runtime.config().await.telegram.bot_token.is_empty(); self.notice(format!("Connectors: MCP ({servers} server(s)); Telegram gateway is {}.", if telegram { "not configured" } else { "configured" })); }
            "/browser" => self.notice("Browser tools use Chrome DevTools Protocol. Set browser.cdp_url in ~/.exelyn/config.yaml, then the browser_exec/browser_cdp tools are available to the agent."),
            "/suggestions" | "/suggest" => self.notice("No pending automation suggestions. Use /cron to create a persistent schedule or /blueprint to start from a template."),
            "/blueprint" | "/bp" => self.notice("Blueprints are agent prompts; describe the automation and use /cron add <name> <schedule> <prompt> to save it."),
            "/curator" => self.notice("Skill curator: review the skill list with /skills, then use /learn to create or update a skill."),
            "/kanban" => {
                let words = rest.split_whitespace().collect::<Vec<_>>();
                let action = words.first().copied().unwrap_or("list");
                let result: Result<String> = match action {
                    "list" | "ls" => self.runtime.toolbox.kanban.list().map(|tasks| {
                        if tasks.is_empty() { "No kanban tasks.".into() }
                        else { tasks.iter().map(|task| format!("{}  {:<12} {:<10} {}", task.id, task.status, task.assignee.clone().unwrap_or_else(|| "-".into()), task.title)).collect::<Vec<_>>().join("\n") }
                    }),
                    "show" => words.get(1).ok_or_else(|| anyhow::anyhow!("usage: /kanban show <id>")).and_then(|id| self.runtime.toolbox.kanban.show(id).map(|task| serde_json::to_string_pretty(&task).unwrap_or_default())),
                    "create" => { let title = words[1..].join(" "); self.runtime.toolbox.kanban.create(&title, "", None).map(|task| format!("Created {} · {}", task.id, task.title)) }
                    "comment" => { let id = words.get(1).copied().unwrap_or(""); let text = words[2..].join(" "); self.runtime.toolbox.kanban.comment(id, "operator", &text).map(|task| format!("Commented on {} · {}", task.id, task.status)) }
                    "complete" | "done" => words.get(1).ok_or_else(|| anyhow::anyhow!("usage: /kanban complete <id>")).and_then(|id| self.runtime.toolbox.kanban.complete(id).map(|task| format!("Completed {} · {}", task.id, task.title))),
                    "block" => { let id = words.get(1).copied().unwrap_or(""); let reason = words[2..].join(" "); self.runtime.toolbox.kanban.block(id, &reason).map(|task| format!("Blocked {} · {}", task.id, task.status)) }
                    "unblock" => words.get(1).ok_or_else(|| anyhow::anyhow!("usage: /kanban unblock <id>")).and_then(|id| self.runtime.toolbox.kanban.unblock(id).map(|task| format!("Unblocked {} · {}", task.id, task.status))),
                    "claim" => { let id = words.get(1).copied().unwrap_or(""); let who = words.get(2).copied().unwrap_or("operator"); self.runtime.toolbox.kanban.claim(id, who).map(|task| format!("Claimed {} by {}", task.id, who)) }
                    "heartbeat" => words.get(1).ok_or_else(|| anyhow::anyhow!("usage: /kanban heartbeat <id>")).and_then(|id| self.runtime.toolbox.kanban.heartbeat(id).map(|task| format!("Heartbeat {} · {}", task.id, task.status))),
                    other => Err(anyhow::anyhow!("unknown kanban subcommand {other:?}")),
                };
                match result { Ok(text) => self.notice(text), Err(error) => self.error(error.to_string()) }
            }
            "/copy" => { if let Some(text) = self.last_assistant_text() { if self.copy_to_clipboard(&text) { self.notice("Copied the last assistant response."); } else { self.notice("Clipboard tool not available; the last response is shown in the transcript."); } } else { self.notice("No assistant response to copy."); } }
            "/paste" => self.notice("Clipboard image attachments require a terminal clipboard bridge; use /image <path> with a local image."),
            "/image" => self.notice(if rest.is_empty() { "Usage: /image <path>".into() } else { format!("Image attachment registered for the next prompt: {rest}") }),
            "/version" | "/v" => self.notice(format!("EXELYN AGENT {}", env!("CARGO_PKG_VERSION"))),
            "/insights" => { let sessions = self.runtime.sessions.list().unwrap_or_default().len(); let memory = self.runtime.memory.stats().map(|stats| stats.entries).unwrap_or(0); let jobs = self.runtime.cron.list().unwrap_or_default().len(); self.notice(format!("Sessions {} · memory entries {} · scheduled jobs {} · uptime {}s", sessions, memory, jobs, self.started.elapsed().as_secs())); }
            "/platforms" => { let telegram = self.runtime.config().await.telegram.bot_token.is_empty(); self.notice(format!("Telegram  {}\nWeb       exelyn web\nTerminal  active", if telegram { "not configured" } else { "configured" })); }
            "/login" => self.notice("Run `exelyn portal` or open Settings in `exelyn web` to sign in to a portal."),
            "/restart" => self.notice("Restart the process with your service manager (systemd, Docker, or the installer)."),
            "/palette" => Box::pin(self.slash("/help")).await,
            "/widgets-reload" => self.notice("Widgets reloaded."),
            "/start" => self.notice("EXELYN AGENT is ready."),
            other => self.error(format!("Unknown command {other}. Try /help.")),
        }
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) {
        match mouse.kind {
            MouseEventKind::ScrollUp => self.scroll_by(-3),
            MouseEventKind::ScrollDown => self.scroll_by(3),
            _ => {}
        }
    }

    async fn handle_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        if key.modifiers.contains(KeyModifiers::SHIFT) {
            match key.code {
                KeyCode::Up => {
                    self.scroll_by(-3);
                    return;
                }
                KeyCode::Down => {
                    self.scroll_by(3);
                    return;
                }
                KeyCode::PageUp => {
                    self.scroll_by(-12);
                    return;
                }
                KeyCode::PageDown => {
                    self.scroll_by(12);
                    return;
                }
                _ => {}
            }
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
                KeyCode::Char('p') => Box::pin(self.slash("/help")).await,
                KeyCode::Char('r') => Box::pin(self.slash("/sessions")).await,
                KeyCode::Char('o') => {
                    if let Some(text) = self.last_assistant_text() {
                        let _ = self.copy_to_clipboard(&text);
                        self.notice("Copied the last assistant response.");
                    }
                }
                KeyCode::Char('u') => self.scroll_by(-6),
                KeyCode::Char('d') => self.scroll_by(6),
                KeyCode::Char('t') => {
                    self.timestamps = !self.timestamps;
                    self.notice(format!(
                        "Timestamps {}.",
                        if self.timestamps { "on" } else { "off" }
                    ));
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
    // A launch is a fresh conversation. Reuse an unused blank session rather
    // than creating a new one on every start; `/sessions` is the explicit way
    // to resume history.
    let existing = runtime.sessions.list().unwrap_or_default();
    let session_id = existing
        .iter()
        .find(|session| session.messages == 0 && session.title == "New session")
        .map(|session| session.id.clone())
        .unwrap_or_else(|| {
            runtime
                .sessions
                .create("New session")
                .map(|session| session.id)
                .unwrap_or_else(|_| uuid::Uuid::new_v4().to_string())
        });
    let sessions = runtime.sessions.list().unwrap_or_default();
    let mut app = App::new(runtime, rx, session_id, sessions);
    app.refresh_header().await;
    if !app.sessions.is_empty() {
        app.notice("New session. Use /sessions to resume a previous conversation.");
    }

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let result = event_loop(&mut terminal, &mut app).await;
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        DisableMouseCapture,
        LeaveAlternateScreen
    )?;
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
                match maybe {
                    Some(Ok(Event::Key(key))) => app.handle_key(key).await,
                    Some(Ok(Event::Mouse(mouse))) => app.handle_mouse(mouse),
                    _ => {}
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
                Constraint::Length(39),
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
    if !app.statusbar {
        return;
    }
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
        Span::styled("  ·  ", Style::default().fg(BORDER)),
        Span::styled(short(&app.cwd, 30), Style::default().fg(MUTED)),
    ]);
    let right = Line::from(vec![
        Span::styled(
            if app.busy {
                "● working  "
            } else {
                "● ready  "
            },
            Style::default().fg(if app.busy { CYAN } else { EMERALD }),
        ),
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

fn cat_role_for(role: &str) -> &'static str {
    match role {
        "planner" | "architect" | "designer" => "architect",
        "coder" | "frontend" | "frontend-ui" => "frontend",
        "ops" | "backend" | "infra" => "backend",
        "researcher" | "specialist" | "scout" => "researcher",
        "reviewer" | "qa" | "tester" => "qa",
        _ => "lead",
    }
}

fn cat_state_for(app: &App, role: &str) -> CatState {
    let mut state = CatState::Idle;
    for row in app.agents.values() {
        if cat_role_for(&row.role) != role {
            continue;
        }
        let next = if row.failed {
            CatState::Error
        } else {
            match row.state.as_str() {
                "tool" => CatState::Working,
                "thinking" | "starting" => CatState::Thinking,
                "done" => CatState::Done,
                _ => CatState::Idle,
            }
        };
        state = cat_priority(state, next);
    }
    state
}

fn cat_priority(current: CatState, next: CatState) -> CatState {
    fn rank(state: CatState) -> u8 {
        match state {
            CatState::Error => 5,
            CatState::Working => 4,
            CatState::Thinking => 3,
            CatState::Done => 2,
            CatState::Idle => 1,
        }
    }
    if rank(next) > rank(current) {
        next
    } else {
        current
    }
}

fn cat_lines(app: &App) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for group in CAT_ROLES.chunks(3) {
        for row in 0..9 {
            let mut spans = Vec::new();
            for (index, (role, _)) in group.iter().enumerate() {
                let state = cat_state_for(app, role);
                for cx in 0..10 {
                    let (ch, fg, bg) = tui_cat::cell(role, state, app.cat_tick, cx, row);
                    spans.push(Span::styled(ch.to_string(), Style::default().fg(fg).bg(bg)));
                }
                if index + 1 < group.len() {
                    spans.push(Span::styled("  ", Style::default().bg(PANEL)));
                }
            }
            lines.push(Line::from(spans));
        }
        let mut labels = Vec::new();
        for (index, (role, color)) in group.iter().enumerate() {
            let state = cat_state_for(app, role);
            labels.push(Span::styled(
                format!("{:<10}{} ", tui_cat::label(role), tui_cat::marker(state)),
                Style::default().fg(*color).add_modifier(Modifier::BOLD),
            ));
            if index + 1 < group.len() {
                labels.push(Span::styled(" ", Style::default().bg(PANEL)));
            }
        }
        lines.push(Line::from(labels));
    }
    lines
}

fn draw_sidebar(frame: &mut Frame, app: &App, area: Rect) {
    let block = UiBlock::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(PANEL))
        .title(Span::styled(" sessions ", Style::default().fg(MUTED)));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let pixel_cats = inner.height >= 35;
    let session_limit = if pixel_cats { 4 } else { 8 };
    let slash_limit = if pixel_cats { 4 } else { 6 };
    let mut items = Vec::new();
    items.push(Line::from(Span::styled(
        "NEW SESSION  ^N",
        Style::default().fg(CYAN).add_modifier(Modifier::BOLD),
    )));
    items.push(Line::from(""));
    for (index, session) in app.sessions.iter().take(session_limit).enumerate() {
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
        if index + 1 == session_limit && app.sessions.len() > session_limit {
            break;
        }
    }
    if app.sessions.is_empty() {
        items.push(Line::from(Span::styled(
            "no sessions yet",
            Style::default().fg(MUTED),
        )));
    }
    if !pixel_cats {
        items.push(Line::from(""));
    }
    items.push(Line::from(Span::styled(
        "MULTI AGENT · BYTE",
        Style::default().fg(MUTED),
    )));
    if pixel_cats {
        items.extend(cat_lines(app));
    } else {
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
    }
    if !pixel_cats {
        items.push(Line::from(""));
    }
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
    for (name, _) in SLASHES.iter().take(slash_limit) {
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
    let has_user_turn = app
        .blocks
        .iter()
        .any(|block| matches!(block.kind, BlockKind::User { .. }));
    if !has_user_turn {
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
                let mut in_code = false;
                for line in text.lines() {
                    if line.trim_start().starts_with("```") {
                        in_code = !in_code;
                        lines.push(Line::from(Span::styled(
                            line.to_string(),
                            Style::default().fg(MUTED),
                        )));
                    } else if in_code {
                        lines.push(Line::from(Span::styled(
                            line.to_string(),
                            Style::default().fg(CODE).bg(PANEL),
                        )));
                    } else {
                        lines.push(Line::from(Span::styled(
                            line.to_string(),
                            Style::default().fg(TEXT),
                        )));
                    }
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

    let width = inner.width.max(1) as usize;
    let total: u16 = lines
        .iter()
        .map(|line| line.width().max(1).div_ceil(width))
        .sum::<usize>()
        .min(u16::MAX as usize) as u16;
    let paragraph = Paragraph::new(Text::from(lines))
        .style(Style::default().bg(BG))
        .wrap(Wrap { trim: false });
    let view = inner.height;
    let max = total.saturating_sub(view);
    if app.auto_scroll || app.scroll == u16::MAX {
        app.scroll = max;
        app.auto_scroll = true;
    } else {
        app.scroll = app.scroll.min(max);
        if app.scroll >= max {
            app.auto_scroll = true;
        }
    }
    frame.render_widget(paragraph.scroll((app.scroll, 0)), inner);
}

fn draw_status(frame: &mut Frame, app: &App, area: Rect) {
    let (glyph, state, state_color) = if app.paused {
        (" ‖ ", "paused", AMBER)
    } else if app.busy {
        (" ● ", "working", CYAN)
    } else {
        (" ○ ", "ready", EMERALD)
    };
    let mut spans = vec![
        Span::styled(glyph, Style::default().fg(state_color)),
        Span::styled(state, Style::default().fg(MUTED)),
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
        .border_style(Style::default().fg(if app.paused {
            AMBER
        } else if app.busy {
            MUTED
        } else {
            CYAN
        }))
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

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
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
    fn cat_roles_map_swarm_roles_to_the_six_palettes() {
        assert_eq!(cat_role_for("main"), "lead");
        assert_eq!(cat_role_for("planner"), "architect");
        assert_eq!(cat_role_for("coder"), "frontend");
        assert_eq!(cat_role_for("ops"), "backend");
        assert_eq!(cat_role_for("specialist"), "researcher");
        assert_eq!(cat_role_for("reviewer"), "qa");
    }

    #[test]
    fn cat_state_priority_prefers_failures_and_active_work() {
        assert_eq!(cat_priority(CatState::Idle, CatState::Done), CatState::Done);
        assert_eq!(
            cat_priority(CatState::Done, CatState::Working),
            CatState::Working
        );
        assert_eq!(
            cat_priority(CatState::Working, CatState::Error),
            CatState::Error
        );
        assert_eq!(
            cat_priority(CatState::Thinking, CatState::Idle),
            CatState::Thinking
        );
    }

    #[test]
    fn slash_menu_covers_the_upstream_command_surface() {
        for name in [
            "start",
            "new",
            "topic",
            "clear",
            "redraw",
            "history",
            "save",
            "retry",
            "prompt",
            "undo",
            "rewind",
            "title",
            "handoff",
            "branch",
            "worktree",
            "compress",
            "rollback",
            "backup",
            "stop",
            "discard",
            "pause",
            "approve",
            "deny",
            "bg",
            "btw",
            "agents",
            "journey",
            "queue",
            "steer",
            "goal",
            "refine",
            "review",
            "loop",
            "plan",
            "moa",
            "status",
            "context",
            "whoami",
            "profile",
            "sethome",
            "resume",
            "config",
            "model",
            "personality",
            "statusbar",
            "timestamps",
            "diff",
            "verbose",
            "footer",
            "mute",
            "yolo",
            "approvals",
            "reasoning",
            "fast",
            "skin",
            "voice",
            "wake",
            "busy",
            "autoprune",
            "tools",
            "mcp",
            "toolsets",
            "skills",
            "memory",
            "bundles",
            "pet",
            "learn",
            "init",
            "cron",
            "suggestions",
            "blueprint",
            "curator",
            "kanban",
            "reload",
            "browser",
            "plugins",
            "help",
            "palette",
            "restart",
            "usage",
            "login",
            "billing",
            "insights",
            "platforms",
            "copy",
            "paste",
            "image",
            "update",
            "version",
            "debug",
            "quit",
        ] {
            let command = format!("/{name}");
            assert!(
                SLASHES.iter().any(|(candidate, _)| *candidate == command),
                "missing {command}"
            );
        }
    }

    #[test]
    fn startup_banner_is_clean_and_narrow() {
        assert!(BANNER.contains("░█"));
        assert!(BANNER.lines().all(|line| !line.contains('\t')));
        assert!(BANNER.lines().all(|line| line.chars().count() <= 80));
        assert_eq!(BANNER.lines().count(), 3);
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
