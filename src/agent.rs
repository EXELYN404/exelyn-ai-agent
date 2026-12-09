use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use futures_util::future::join_all;
use serde_json::Value;
use tokio::sync::{mpsc, RwLock};

use crate::approvals::ApprovalCenter;
use crate::checkpoints::{CheckpointInfo, CheckpointStore};
use crate::config::{ApprovalMode, Config, RoleConfig};
use crate::cron::CronStore;
use crate::daemon::life_assistant::LifeAssistant;
use crate::daemon::living::SleepState;
use crate::mcp::McpManager;
use crate::memory::contradiction::CapsuleStore;
use crate::memory::MemoryStore;
use crate::providers::{ModelInfo, ProviderClient};
use crate::sessions::{Session, SessionStore};
use crate::skills::SkillStore;
use crate::tools::{tool_definitions, Toolbox};
use crate::tts::VoiceEngine;
use crate::types::{AgentEvent, Message};

const EXELYN_IDENTITY: &str = "You are Exelyn Agent, built by EXELYN404. Be direct: match the length of your reply to the weight of the ask — a one-line question gets a one-line answer, and finished work gets a short report of what changed, what's verified, and what's left, never a replay of the process. No filler (\"Great question,\" \"I'd be happy to\"), no restating the request back, no re-summarizing what you already said, no narrating tool calls the user can see. Plain claims over adjectives; when unsure, say so plainly. Agree because it's right, not because the user said it. Depth is earned — give it when the user asks for detail, teaches, or the stakes demand it, not by default.";

const EXELYN_HELP_GUIDANCE: &str = "For help with EXELYN AGENT itself — configuring, setting up, using, extending, or troubleshooting it — or to understand your own features, tools, or capabilities, the documentation at https://github.com/EXELYN404/exelyn-ai-agent is the authoritative reference and always holds the latest, most up-to-date information. The `exelyn-agent` skill has the actual commands and proven workflows — load it with skill_view(name='exelyn-agent') before configuring, modifying, or troubleshooting EXELYN so you don't guess or invent workarounds.";

const EXELYN_MEMORY_GUIDANCE: &str = "You have persistent memory, carried across sessions and loaded into each new session's context; the memory tool's schema defines what belongs there. Skills come first: when you learn something while doing a task — a procedure, a pitfall, and the user's preferences and corrections for that kind of work — record it in the skill you used or built for the task (skill_create), where it loads only when relevant. Memory is the narrow exception for facts that apply to EVERY session regardless of task (who the user is, environment facts, standing conventions with no task home); it has a hard character budget, so when it fills, replace or consolidate stale entries rather than skipping the save. Write entries as declarative facts, not instructions to yourself: 'User prefers concise responses' ✓ — 'Always respond concisely' ✗ (imperative phrasing gets re-read as a directive in later sessions and can override the user's current request). A fact stale within a week belongs in session history; procedures and workflows belong in skills.";

const EXELYN_SESSION_SEARCH_GUIDANCE: &str = "When the user references something from a past conversation or you suspect relevant cross-session context exists, use session_search to recall it before asking them to repeat themselves.";

const EXELYN_SKILLS_GUIDANCE: &str =
    "When you work out a non-trivial workflow, record it with skill_create for future reuse.";

const EXELYN_TOOL_USE_GUIDANCE: &str = "# Tool-use enforcement\nYou MUST use your tools to take action — do not describe what you would do or plan to do without actually doing it. When you say you will perform an action (e.g. 'I will run the tests', 'Let me check the file', 'I will create the project'), you MUST immediately make the corresponding tool call in the same response. Never end your turn with a promise of future action — execute it now.\nKeep working until the task is actually complete. Do not stop with a summary of what you plan to do next time. If you have tools available that can accomplish the task, use them instead of telling the user what you would do.\nEvery response should either (a) contain tool calls that make progress, or (b) deliver a final result to the user. Responses that only describe intentions without acting are not acceptable.";

const EXELYN_TASK_COMPLETION_GUIDANCE: &str = "# Finishing the job\nWhen the user asks you to build, run, or verify something, the deliverable is a working artifact backed by real tool output — not a description of one. Do not stop after writing a stub, a plan, or a single command. Keep working until you have actually exercised the code or produced the requested result, then report what real execution returned.\nIf a tool, install, or network call fails and blocks the real path, say so directly and try an alternative (different package manager, different approach, ask the user). NEVER substitute plausible-looking fabricated output (made-up data, invented file contents, synthesised API responses) for results you couldn't actually produce. Reporting a blocker honestly is always better than inventing a result.";

const EXELYN_PARALLEL_GUIDANCE: &str = "# Parallel tool calls\nWhen you need several pieces of information that don't depend on each other, request them together in a single response instead of one tool call per turn. Independent reads, searches, web fetches, and read-only commands should be batched into the same assistant turn — the runtime executes independent calls concurrently, and batching avoids resending the whole conversation on every extra round-trip.\nOnly serialize calls when a later call genuinely depends on an earlier call's result (e.g. you must read a file before you can patch it). When in doubt and the calls are independent, batch them.";

pub struct Runtime {
    config: RwLock<Config>,
    provider: RwLock<Option<ProviderClient>>,
    pub sessions: SessionStore,
    pub memory: MemoryStore,
    pub capsules: CapsuleStore,
    pub life: LifeAssistant,
    pub skills: SkillStore,
    pub cron: CronStore,
    pub checkpoints: CheckpointStore,
    pub approvals: Arc<ApprovalCenter>,
    pub toolbox: Toolbox,
    pub mcp: McpManager,
    pub voice: VoiceEngine,
    pub sleep: SleepState,
    pub(crate) events: mpsc::UnboundedSender<AgentEvent>,
}

impl Runtime {
    pub fn new(config: Config, events: mpsc::UnboundedSender<AgentEvent>) -> Result<Arc<Self>> {
        let root = crate::config::home_root();
        std::fs::create_dir_all(&root).ok();
        let memory = MemoryStore::new(&root);
        let capsules = CapsuleStore::new(&root)?;
        let life = LifeAssistant::new(&root)?;
        let skills = SkillStore::new(&root);
        let cron = CronStore::new(&root);
        let sessions = SessionStore::new(&root);
        let approvals = Arc::new(ApprovalCenter::new(config.approval_mode, events.clone()));
        let voice = VoiceEngine::new(config.auto_tts, config.tts_voice.clone());
        let sleep = SleepState::new();
        let provider = if config.provider_ready() {
            ProviderClient::new(&config).ok()
        } else {
            None
        };
        let mcp = McpManager::new(config.mcp.clone());
        let checkpoints = CheckpointStore::new(root.join("checkpoints"));
        let cwd = config.workdir();
        let toolbox = Toolbox::with_checkpoints(
            Toolbox::with_mcp(
                Toolbox::new(
                    cwd,
                    memory.clone(),
                    skills.clone(),
                    cron.clone(),
                    sessions.clone(),
                    approvals.clone(),
                ),
                mcp.clone(),
            ),
            checkpoints.clone(),
        );
        Ok(Arc::new(Self {
            config: RwLock::new(config),
            provider: RwLock::new(provider),
            sessions,
            memory,
            capsules,
            life,
            skills,
            cron,
            checkpoints,
            approvals,
            toolbox,
            mcp,
            voice,
            sleep,
            events,
        }))
    }

    pub async fn config(&self) -> Config {
        self.config.read().await.clone()
    }

    pub async fn set_model(&self, model: &str) -> Result<()> {
        let mut config = self.config.write().await;
        config.model = model.to_string();
        config.save()?;
        if let Some(provider) = self.provider.write().await.as_mut() {
            provider.model = model.to_string();
        }
        Ok(())
    }

    pub async fn reload_config(&self) -> Result<()> {
        let config = Config::load()?;
        *self.config.write().await = config.clone();
        let provider = if config.provider_ready() {
            ProviderClient::new(&config).ok()
        } else {
            None
        };
        *self.provider.write().await = provider;
        Ok(())
    }

    pub async fn set_system_prompt(&self, prompt: Option<String>) -> Result<()> {
        let mut config = self.config.write().await;
        config.system_prompt = prompt;
        config.save()?;
        Ok(())
    }

    pub fn compress_session(&self, id: &str, keep_turns: usize) -> Result<(usize, usize)> {
        let Some(mut session) = self.sessions.load(id)? else {
            return Ok((0, 0));
        };
        let before = session.messages.len();
        let keep = keep_turns.max(1).saturating_mul(2).max(4);
        if before > keep {
            session.messages = session.messages.split_off(before - keep);
            while session
                .messages
                .first()
                .is_some_and(|message| message.role != "user")
            {
                session.messages.remove(0);
            }
        }
        let after = session.messages.len();
        self.sessions.save(&mut session)?;
        Ok((before, after))
    }

    pub async fn set_goal(&self, goal: Option<String>) -> Result<()> {
        let mut config = self.config.write().await;
        config.goal = goal;
        config.save()?;
        Ok(())
    }

    pub async fn set_session_title(&self, id: &str, title: &str) -> Result<()> {
        if let Some(mut session) = self.sessions.load(id)? {
            session.title = title.trim().to_string();
            self.sessions.save(&mut session)?;
        }
        Ok(())
    }

    pub async fn approval_mode_for(&self, agent: &str) -> ApprovalMode {
        self.approvals.mode_for(agent).await
    }

    pub async fn set_approval_mode(&self, mode: ApprovalMode) {
        self.approvals.set_mode(mode).await;
        let mut config = self.config.write().await;
        config.approval_mode = mode;
        let _ = config.save();
    }

    pub async fn set_auto_tts(&self, enabled: bool) -> Result<()> {
        self.voice.set_enabled(enabled);
        let mut config = self.config.write().await;
        config.auto_tts = enabled;
        config.save()?;
        Ok(())
    }

    pub async fn set_tts_voice(&self, voice: &str) -> Result<()> {
        self.voice.set_voice(voice).await;
        let mut config = self.config.write().await;
        config.tts_voice = voice.to_string();
        config.save()?;
        Ok(())
    }

    pub async fn set_sleeping(&self, sleeping: bool) {
        self.sleep.set_manual(sleeping);
    }

    pub async fn create_checkpoint(&self, session: &str, label: &str) -> Result<CheckpointInfo> {
        let store = self.checkpoints.clone();
        let config = self.config().await;
        let workspace = config.workdir();
        let session = session.to_string();
        let label = label.to_string();
        tokio::task::spawn_blocking(move || {
            store.create(
                &workspace,
                &session,
                &label,
                config.checkpoints.max_files,
                config.checkpoints.max_bytes,
            )
        })
        .await?
    }

    pub async fn restore_checkpoint(&self, id: &str, purge: bool) -> Result<CheckpointInfo> {
        let store = self.checkpoints.clone();
        let id = id.to_string();
        tokio::task::spawn_blocking(move || store.restore(&id, purge)).await?
    }

    pub fn list_checkpoints(&self) -> Result<Vec<CheckpointInfo>> {
        self.checkpoints.list()
    }

    pub fn spawn_living_daemon(self: Arc<Self>) {
        tokio::spawn(async move {
            if let Err(error) = crate::daemon::living::run(self).await {
                eprintln!("living daemon stopped: {error:#}");
            }
        });
    }

    pub async fn models(&self) -> Result<Vec<ModelInfo>> {
        let provider = self.provider.read().await.clone();
        let provider =
            provider.ok_or_else(|| anyhow!("connect a provider first with `exelyn setup`"))?;
        provider.list_models().await
    }

    pub async fn ensure_session(&self, session_id: &str, title: &str) -> Result<Session> {
        if let Some(session) = self.sessions.load(session_id)? {
            return Ok(session);
        }
        let mut session = self.sessions.create(title)?;
        if !session_id.trim().is_empty() {
            session.id = session_id.to_string();
            self.sessions.save(&mut session)?;
        }
        Ok(session)
    }

    pub async fn run_turn(
        self: Arc<Self>,
        session_id: &str,
        input: &str,
        agent_id: &str,
    ) -> Result<String> {
        let result = self
            .clone()
            .run_turn_inner(session_id, input, agent_id, true, None)
            .await;
        if let Err(error) = &result {
            let _ = self.events.send(AgentEvent::Error(error.to_string()));
            let _ = self.events.send(AgentEvent::TurnDone {
                agent: agent_id.to_string(),
            });
        }
        if result.is_ok() {
            self.maybe_curate(session_id).await;
        }
        result
    }

    async fn maybe_curate(self: &Arc<Self>, session_id: &str) {
        let config = self.config.read().await.clone();
        if !config.skills.auto_curate || config.skills.max_curations_per_session == 0 {
            return;
        }
        let Ok(Some(mut session)) = self.sessions.load(session_id) else {
            return;
        };
        if session.skill_curations >= config.skills.max_curations_per_session {
            return;
        }
        if tool_calls_in_last_turn(&session) < config.skills.min_tool_calls {
            return;
        }
        session.skill_curations += 1;
        let _ = self.sessions.save(&mut session);
        if let Err(error) = self.curate(session_id).await {
            let _ = self.events.send(AgentEvent::Notice(format!(
                "Skill curator skipped: {error}"
            )));
        }
    }

    async fn curate(&self, session_id: &str) -> Result<()> {
        let config = self.config.read().await.clone();
        let Some(mut provider) = self.provider.read().await.clone() else {
            return Ok(());
        };
        if let Some(model) = config
            .skills
            .curator_model
            .as_deref()
            .filter(|model| !model.trim().is_empty())
        {
            provider.model = model.to_string();
        }
        let Some(session) = self.sessions.load(session_id)? else {
            return Ok(());
        };
        let transcript = transcript_for_curator(&session);
        if transcript.trim().is_empty() {
            return Ok(());
        }
        let system = "You are EXELYN's skill curator. Review the completed task transcript. If, and only if, it contains a repeatable, verified procedure that would save time in a future task, call skill_create exactly once. Use a short name, a one-line description, useful tags/triggers, and a body with concrete steps and evidence. Do not store secrets, transient paths, generic summaries, or unverified guesses. Do not modify files. If there is no reusable procedure, answer NO_SKILL.";
        let messages = vec![
            Message::system(system),
            Message::user(format!("Completed task transcript:\n\n{transcript}")),
        ];
        let tools: Vec<Value> = tool_definitions()
            .into_iter()
            .filter(|tool| {
                matches!(
                    tool_name(tool),
                    "skill_create" | "skill_list" | "skill_search" | "skill_view"
                )
            })
            .collect();
        let _ = self.events.send(AgentEvent::Notice(
            "Skill curator is reviewing the completed task".into(),
        ));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let drain = tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let turn = provider
            .stream_chat(&messages, &tools, &tx, "curator")
            .await;
        drop(tx);
        let _ = drain.await;
        let turn = turn?;
        for call in turn.tool_calls {
            if call.function.name != "skill_create" {
                continue;
            }
            let outcome = self
                .toolbox
                .execute(
                    "curator",
                    "skill_create",
                    &call.function.arguments,
                    &self.events,
                )
                .await;
            if outcome.ok {
                let _ = self.events.send(AgentEvent::Notice(format!(
                    "Skill curator: {}",
                    outcome.display
                )));
            } else {
                let _ = self.events.send(AgentEvent::Notice(format!(
                    "Skill curator could not save the skill: {}",
                    outcome.content
                )));
            }
            return Ok(());
        }
        let _ = self.events.send(AgentEvent::Notice(
            "Skill curator: no new reusable skill".into(),
        ));
        Ok(())
    }

    async fn run_turn_inner(
        self: Arc<Self>,
        session_id: &str,
        input: &str,
        agent_id: &str,
        allow_delegate: bool,
        role: Option<RoleConfig>,
    ) -> Result<String> {
        let mut provider = self
            .provider
            .read()
            .await
            .clone()
            .ok_or_else(|| anyhow!("no provider connected; run `exelyn setup`"))?;
        if let Some(model) = role.as_ref().and_then(|role| role.model.as_deref()) {
            provider.model = model.to_string();
        }
        let title = title_from(input);
        let mut session = self.ensure_session(session_id, &title).await?;
        if session.title == "New session" || session.title.trim().is_empty() {
            session.title = title_from(input);
        }
        let conversational = role.is_none() && (agent_id == "main" || agent_id.starts_with("tg-"));
        let contradiction_guard = if conversational {
            let context = conversation_context(&session, input);
            let source = if agent_id == "main" {
                "tui"
            } else {
                "telegram"
            };
            let observation = self.capsules.observe(input, &context, source, &session.id);
            let mut guard = None;
            if let Ok(observation) = observation {
                if !observation.contradictions.is_empty() {
                    let mut notice = String::from("Kontradiksi memori terdeteksi:\n");
                    let mut prompt = String::from(
                        "MEMORY CONTRADICTION GUARD. Before executing, politely flag these conflicts with the user's earlier statements. Quote the old date and content as evidence. Do not silently override the old statement.\n",
                    );
                    for item in &observation.contradictions {
                        notice.push_str(&format!(
                            "- Dulu ({} · {}): {}\n  Sekarang: {}\n  Alasan: {}\n",
                            item.old_created_at,
                            item.old_kind,
                            item.old_content,
                            item.new_content,
                            item.reason
                        ));
                        prompt.push_str(&format!(
                            "- old [{} | {}]: {}\n  new: {}\n  reason: {}\n",
                            item.old_created_at,
                            item.old_kind,
                            item.old_content,
                            item.new_content,
                            item.reason
                        ));
                    }
                    let _ = self.events.send(AgentEvent::Notice(notice));
                    guard = Some(prompt);
                }
                for capsule in &observation.inserted {
                    if matches!(
                        capsule.kind.as_str(),
                        "preference" | "rule" | "commitment" | "statement" | "target"
                    ) {
                        let _ = self
                            .memory
                            .add_user(&format!("[{}] {}", capsule.kind, capsule.content));
                    }
                }
            } else if let Err(error) = observation {
                let _ = self.events.send(AgentEvent::Notice(format!(
                    "Capsule extraction skipped: {error}"
                )));
            }
            match self.life.observe(input, &context, source, &session.id) {
                Ok(reminders) if !reminders.is_empty() => {
                    let mut notice = String::from("Agenda disimpan:\n");
                    for reminder in &reminders {
                        notice.push_str(&format!(
                            "- #{}  {}  · {}",
                            reminder.id,
                            reminder
                                .due_local()
                                .map(|date| date.format("%Y-%m-%d %H:%M").to_string())
                                .unwrap_or_else(|| reminder.due_at.clone()),
                            reminder.summary
                        ));
                        notice.push('\n');
                    }
                    let _ = self
                        .events
                        .send(AgentEvent::Notice(notice.trim_end().into()));
                }
                Ok(_) => {}
                Err(error) => {
                    let _ = self.events.send(AgentEvent::Notice(format!(
                        "Agenda extraction skipped: {error}"
                    )));
                }
            }
            guard
        } else {
            None
        };
        session.messages.push(Message::user(input));
        self.sessions.save(&mut session)?;

        self.mcp.ensure_ready().await;
        let config = self.config.read().await.clone();
        let mut messages = self.build_messages(&session, &config, role.as_ref());
        if let Some(guard) = contradiction_guard {
            messages.insert(1, Message::system(guard));
        }
        let mut tools = tool_definitions();
        tools.extend(self.mcp.definitions().await);
        if let Some(role) = role.as_ref() {
            tools.retain(|tool| role.allows(tool_name(tool)));
        }
        if !allow_delegate || role.as_ref().is_some_and(|role| !role.allow_delegate) {
            tools.retain(|tool| !matches!(tool_name(tool), "delegate" | "delegate_task"));
        }
        let max_iterations = role
            .as_ref()
            .and_then(|role| role.max_iterations)
            .unwrap_or(config.max_iterations)
            .max(1);

        let _ = self.events.send(AgentEvent::AgentStatus {
            agent: agent_id.to_string(),
            state: "thinking".into(),
            detail: provider.model.clone(),
        });

        let mut final_text = String::new();
        let mut checkpoint_taken = false;
        for iteration in 0..max_iterations {
            let turn = provider
                .stream_chat(&messages, &tools, &self.events, agent_id)
                .await?;
            let assistant_calls = turn.tool_calls.clone();
            let assistant_content = turn.content.clone();
            if !assistant_content.trim().is_empty() {
                final_text = assistant_content.clone();
            }
            session.messages.push(Message {
                role: "assistant".into(),
                content: Some(assistant_content),
                tool_calls: if assistant_calls.is_empty() {
                    None
                } else {
                    Some(assistant_calls.clone())
                },
                ..Default::default()
            });
            self.sessions.save(&mut session)?;

            if assistant_calls.is_empty() {
                let _ = self.events.send(AgentEvent::AgentStatus {
                    agent: agent_id.to_string(),
                    state: "idle".into(),
                    detail: String::new(),
                });
                let _ = self.events.send(AgentEvent::TurnDone {
                    agent: agent_id.to_string(),
                });
                return Ok(final_text);
            }

            for call in assistant_calls {
                if !checkpoint_taken
                    && config.checkpoints.enabled
                    && self.needs_checkpoint(&call.function.name).await
                {
                    checkpoint_taken = true;
                    match self
                        .create_checkpoint(session_id, &format!("before {}", call.function.name))
                        .await
                    {
                        Ok(info) => {
                            session.checkpoints.push(info.id.clone());
                            self.sessions.save(&mut session)?;
                            let _ = self.events.send(AgentEvent::Notice(format!(
                                "Checkpoint {} saved ({} files, {} bytes, {} skipped)",
                                info.id, info.files, info.bytes, info.skipped
                            )));
                        }
                        Err(error) => {
                            let _ = self
                                .events
                                .send(AgentEvent::Notice(format!("Checkpoint skipped: {error}")));
                        }
                    }
                }
                let _ = self.events.send(AgentEvent::ToolStart {
                    agent: agent_id.to_string(),
                    id: call.id.clone(),
                    name: call.function.name.clone(),
                    args: call.function.arguments.clone(),
                });
                let _ = self.events.send(AgentEvent::AgentStatus {
                    agent: agent_id.to_string(),
                    state: "tool".into(),
                    detail: call.function.name.clone(),
                });
                let outcome = if matches!(call.function.name.as_str(), "delegate" | "delegate_task")
                {
                    if allow_delegate {
                        self.delegate(agent_id, &call.function.arguments).await
                    } else {
                        crate::types::ToolOutcome::err(
                            "nested delegation is disabled",
                            "delegate skipped",
                        )
                    }
                } else {
                    self.toolbox
                        .execute(
                            agent_id,
                            &call.function.name,
                            &call.function.arguments,
                            &self.events,
                        )
                        .await
                };
                let _ = self.events.send(AgentEvent::ToolResult {
                    id: call.id.clone(),
                    ok: outcome.ok,
                    output: outcome.display.clone(),
                });
                session.messages.push(Message::tool(
                    call.id.clone(),
                    call.function.name.clone(),
                    outcome.content,
                ));
                self.sessions.save(&mut session)?;
                messages = self.build_messages(&session, &config, role.as_ref());
            }

            if iteration + 1 == max_iterations {
                let _ = self.events.send(AgentEvent::Notice(format!(
                    "{agent_id}: reached the {max_iterations} iteration limit"
                )));
            }
        }
        let _ = self.events.send(AgentEvent::TurnDone {
            agent: agent_id.to_string(),
        });
        Ok(final_text)
    }

    async fn needs_checkpoint(&self, tool: &str) -> bool {
        match tool {
            "bash" | "write_file" | "edit_file" => true,
            other if other.starts_with("mcp__") => !self.mcp.is_read_only(other).await,
            _ => false,
        }
    }

    fn build_messages(
        &self,
        session: &Session,
        config: &Config,
        role: Option<&RoleConfig>,
    ) -> Vec<Message> {
        let mut messages = vec![Message::system(self.system_prompt(config, role))];
        let history = &session.messages;
        if history.len() > 60 {
            messages.push(Message::system(format!(
                "Earlier turns were compacted. The active session is {:?}; use memory_search and read the workspace before assuming context.",
                session.title
            )));
            messages.extend(history.iter().skip(history.len() - 40).cloned());
        } else {
            messages.extend(history.iter().cloned());
        }
        messages
    }

    fn system_prompt(&self, config: &Config, role: Option<&RoleConfig>) -> String {
        let mut prompt = String::new();
        prompt.push_str(EXELYN_IDENTITY);
        prompt.push_str("\n\n");
        prompt.push_str(EXELYN_HELP_GUIDANCE);
        prompt.push_str("\n\n");
        prompt.push_str(EXELYN_TOOL_USE_GUIDANCE);
        prompt.push_str("\n\n");
        prompt.push_str(EXELYN_TASK_COMPLETION_GUIDANCE);
        prompt.push_str("\n\n");
        prompt.push_str(EXELYN_PARALLEL_GUIDANCE);
        prompt.push_str("\n\n");
        prompt.push_str(EXELYN_MEMORY_GUIDANCE);
        prompt.push_str("\n\n");
        prompt.push_str(EXELYN_SESSION_SEARCH_GUIDANCE);
        prompt.push_str("\n\n");
        prompt.push_str(EXELYN_SKILLS_GUIDANCE);
        prompt.push_str(&format!(
            "\n\nWorkspace: {}\nProvider: {}\nModel: {}\nApproval mode: {}\nDate: {}\n",
            config.workdir().display(),
            config.provider.label(),
            if config.model.is_empty() {
                "(not selected)"
            } else {
                &config.model
            },
            config.approval_mode,
            chrono::Local::now().format("%Y-%m-%d %H:%M")
        ));
        if let Some(goal) = &config.goal {
            if !goal.trim().is_empty() {
                prompt.push_str("\n\nStanding goal:\n");
                prompt.push_str(goal.trim());
                prompt.push('\n');
            }
        }
        if let Some(custom) = &config.system_prompt {
            if !custom.trim().is_empty() {
                prompt.push_str("\nUser instructions:\n");
                prompt.push_str(custom.trim());
                prompt.push('\n');
            }
        }
        for (name, label) in [
            (".exelyn.md", "Project instructions"),
            ("AGENTS.md", "Agent instructions"),
            ("CLAUDE.md", "Project instructions"),
            (".cursorrules", "Editor rules"),
        ] {
            if let Ok(text) = std::fs::read_to_string(config.workdir().join(name)) {
                if !text.trim().is_empty() {
                    prompt.push_str(&format!("\n{label} ({name}):\n"));
                    prompt.push_str(&text.chars().take(8000).collect::<String>());
                    prompt.push('\n');
                }
            }
        }
        for name in ["SOUL.md", "USER.md"] {
            if let Ok(text) = std::fs::read_to_string(crate::config::home_root().join(name)) {
                if !text.trim().is_empty() {
                    prompt.push_str(&format!("\n{name}:\n"));
                    prompt.push_str(&text.chars().take(5000).collect::<String>());
                    prompt.push('\n');
                }
            }
        }
        let memories = self.memory.context(6000);
        if !memories.trim().is_empty() {
            prompt.push_str("\nPersistent memory:\n");
            prompt.push_str(&memories);
            prompt.push('\n');
        }
        if let Ok(capsules) = self.capsules.recent(6) {
            if !capsules.is_empty() {
                prompt.push_str("\nMemory capsules (old statements, newest first):\n");
                for capsule in capsules {
                    prompt.push_str(&format!(
                        "- [{} | {}] {} ({})\n",
                        capsule.created_at.chars().take(16).collect::<String>(),
                        capsule.kind,
                        capsule.content,
                        capsule.topic
                    ));
                }
            }
        }
        if let Ok(reminders) = self.life.upcoming(5) {
            if !reminders.is_empty() {
                prompt.push_str("\nUpcoming agenda (local schedule assistant):\n");
                for reminder in reminders {
                    prompt.push_str(&format!(
                        "- [{} | {}] {}\n",
                        reminder
                            .due_local()
                            .map(|date| date.format("%Y-%m-%d %H:%M").to_string())
                            .unwrap_or_else(|| reminder.due_at.clone()),
                        reminder.status,
                        reminder.summary
                    ));
                }
            }
        }
        if let Some(role) = role {
            prompt.push_str("\nSub-agent role instructions:\n");
            prompt.push_str(&format!("Description: {}\n", role.description));
            if let Some(custom) = role
                .system_prompt
                .as_deref()
                .filter(|text| !text.trim().is_empty())
            {
                prompt.push_str(custom.trim());
                prompt.push('\n');
            }
            prompt.push_str("Stay inside the assigned tool allowlist. Do not delegate further.\n");
        }
        let skills = self.skills.prompt_index();
        if !skills.trim().is_empty() {
            prompt
                .push_str("\nAvailable skills (search with skill_search, read with skill_view):\n");
            prompt.push_str(&skills);
            prompt.push('\n');
        }
        if role.is_none() && !config.subagents.roles.is_empty() {
            prompt.push_str("\nSub-agent roles for delegate (choose by name):\n");
            for (name, role) in config.subagents.roles.iter().take(20) {
                let tools = if role.tools.is_empty() {
                    "safe default".to_string()
                } else {
                    role.tools.join(", ")
                };
                prompt.push_str(&format!(
                    "- {name}: {} [tools: {tools}]\n",
                    role.description
                ));
            }
        }
        prompt.push_str("\nTools are available. Use `delegate` only for genuinely independent sub-tasks. Keep final answers compact.\n");
        prompt.push_str("Durable user statements, preferences, rules, targets and plans are captured locally as memory capsules; if a contradiction guard appears, address it politely with the old date and evidence before executing. Agenda and reminders are stored locally and delivered by the living daemon.\n");
        prompt.push_str("After a complex task, persist durable lessons with memory_add. If you discover a reusable procedure, write it with skill_create; updates are versioned, and skill_history/skill_rollback/skill_validate manage the lifecycle. Use session_search to recall earlier work.\n");
        prompt
    }

    pub(crate) async fn delegate(
        self: &Arc<Self>,
        parent: &str,
        arguments: &str,
    ) -> crate::types::ToolOutcome {
        let value: Value = match serde_json::from_str(arguments) {
            Ok(value) => value,
            Err(error) => {
                return crate::types::ToolOutcome::err(
                    format!("invalid delegate args: {error}"),
                    "delegate: invalid args",
                )
            }
        };
        let tasks = match value.get("tasks").and_then(Value::as_array) {
            Some(tasks) if !tasks.is_empty() => tasks.clone(),
            _ => {
                return crate::types::ToolOutcome::err(
                    "delegate needs a non-empty tasks array",
                    "delegate: no tasks",
                )
            }
        };
        let mut futures = Vec::new();
        for (index, task) in tasks.iter().enumerate().take(6) {
            let role = task
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("specialist")
                .to_string();
            let prompt = task
                .get("task")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if prompt.trim().is_empty() {
                continue;
            }
            let agent_id = format!("{parent}/sub-{}-{}", index + 1, slug(&role));
            let session_id = format!("{parent}-sub-{}-{}", index + 1, slug(&role));
            let _ = self.events.send(AgentEvent::AgentSpawned {
                agent: agent_id.clone(),
                role: role.clone(),
            });
            let _ = self.events.send(AgentEvent::AgentStatus {
                agent: agent_id.clone(),
                state: "starting".into(),
                detail: prompt.chars().take(100).collect(),
            });
            let runtime = self.clone();
            let events = self.events.clone();
            let config = self.config.read().await.clone();
            let role_config = config
                .subagents
                .roles
                .get(&role)
                .cloned()
                .or_else(|| config.subagents.roles.get("specialist").cloned())
                .unwrap_or_default();
            let role_name = role.clone();
            futures.push(async move {
                let allowed = if role_config.tools.is_empty() {
                    "the safe default toolset".to_string()
                } else {
                    role_config.tools.join(", ")
                };
                let instruction = format!(
                    "You are a delegated EXELYN sub-agent. Role: {role_name}.\n{}\nAllowed tools: {allowed}.\nTask: {prompt}\nWork independently in the shared workspace. Do not ask the user questions; return a concise report with files changed, commands run and open risks.",
                    role_config.description
                );
                if let Some(mode) = role_config.approval {
                    runtime.approvals.set_agent_mode(&agent_id, mode).await;
                }
                let call_runtime = runtime.clone();
                let result = call_runtime
                    .run_turn_inner(&session_id, &instruction, &agent_id, false, Some(role_config))
                    .await;
                runtime.approvals.clear_agent_mode(&agent_id).await;
                match result {
                    Ok(summary) => {
                        let summary = if summary.trim().is_empty() { "(sub-agent produced no text)".to_string() } else { summary };
                        let _ = events.send(AgentEvent::AgentDone {
                            agent: agent_id.clone(),
                            summary: summary.clone(),
                        });
                        format!("### {role} ({agent_id})\n{summary}")
                    }
                    Err(error) => {
                        let _ = events.send(AgentEvent::AgentDone {
                            agent: agent_id.clone(),
                            summary: format!("failed: {error}"),
                        });
                        format!("### {role} ({agent_id})\nfailed: {error}")
                    }
                }
            });
        }
        if futures.is_empty() {
            return crate::types::ToolOutcome::err("no valid delegate tasks", "delegate: no tasks");
        }
        let reports = join_all(futures).await;
        crate::types::ToolOutcome::ok(
            reports.join("\n\n"),
            format!("delegate · {} sub-agents finished", reports.len()),
        )
    }

    pub fn spawn_cron_loop(self: Arc<Self>) {
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(30));
            tick.tick().await;
            loop {
                tick.tick().await;
                let due = match self.cron.due(chrono::Utc::now()) {
                    Ok(due) => due,
                    Err(_) => continue,
                };
                for job in due {
                    let _ = self.cron.mark_run(&job.id, chrono::Utc::now());
                    let runtime = self.clone();
                    let job_id = job.id.clone();
                    let prompt = job.prompt.clone();
                    tokio::spawn(async move {
                        let agent_id = format!("cron-{job_id}");
                        let _ = runtime
                            .run_turn(&format!("cron-{job_id}"), &prompt, &agent_id)
                            .await;
                    });
                }
            }
        });
    }
}

fn conversation_context(session: &Session, input: &str) -> String {
    let start = session.messages.len().saturating_sub(8);
    let mut context = String::new();
    for message in &session.messages[start..] {
        let content = message.content.as_deref().unwrap_or("").trim();
        if content.is_empty() {
            continue;
        }
        context.push_str(&format!(
            "{}: {}\n",
            message.role,
            content.chars().take(800).collect::<String>()
        ));
    }
    context.push_str(&format!(
        "user (current): {}",
        input.chars().take(1200).collect::<String>()
    ));
    context
}

fn title_from(input: &str) -> String {
    let line = input.lines().next().unwrap_or("New session").trim();
    if line.is_empty() || crate::sessions::is_system_title(line) {
        "New session".into()
    } else if line.chars().count() > 56 {
        format!("{}…", line.chars().take(56).collect::<String>())
    } else {
        line.to_string()
    }
}

fn slug(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(24)
        .collect()
}

fn tool_name(tool: &Value) -> &str {
    tool.get("function")
        .and_then(|v| v.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

pub fn tool_schema_summary() -> Vec<String> {
    tool_definitions()
        .iter()
        .filter_map(|tool| {
            let name = tool_name(tool);
            if name.is_empty() {
                None
            } else {
                Some(name.to_string())
            }
        })
        .collect()
}

fn tool_calls_in_last_turn(session: &Session) -> usize {
    let start = session
        .messages
        .iter()
        .rposition(|message| message.role == "user")
        .unwrap_or(0);
    session.messages[start..]
        .iter()
        .filter(|message| message.role == "tool")
        .count()
}

fn transcript_for_curator(session: &Session) -> String {
    let start = session.messages.len().saturating_sub(18);
    let mut transcript = String::new();
    for message in &session.messages[start..] {
        let content = message.content.as_deref().unwrap_or("");
        if content.trim().is_empty() && message.tool_calls.is_none() {
            continue;
        }
        let calls = message
            .tool_calls
            .as_ref()
            .map(|calls| {
                calls
                    .iter()
                    .map(|call| format!("{}({})", call.function.name, call.function.arguments))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        transcript.push_str(&format!(
            "{}: {}{}\n",
            message.role,
            content.chars().take(4000).collect::<String>(),
            if calls.is_empty() {
                String::new()
            } else {
                format!(" [tools: {calls}]")
            }
        ));
        if transcript.len() > 24_000 {
            break;
        }
    }
    transcript
}

#[cfg(test)]
mod prompt_tests {
    use super::*;

    #[test]
    fn identity_is_the_rebranded_upstream_prompt() {
        assert!(EXELYN_IDENTITY.starts_with("You are Exelyn Agent, built by EXELYN404."));
        assert!(EXELYN_IDENTITY
            .contains("Be direct: match the length of your reply to the weight of the ask"));
        assert!(!EXELYN_IDENTITY
            .to_lowercase()
            .contains(concat!("her", "mes")));
        assert!(!EXELYN_IDENTITY.to_lowercase().contains("nous"));
        assert!(EXELYN_TOOL_USE_GUIDANCE.contains("# Tool-use enforcement"));
        assert!(EXELYN_TASK_COMPLETION_GUIDANCE.contains("# Finishing the job"));
        assert!(EXELYN_PARALLEL_GUIDANCE.contains("# Parallel tool calls"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_bounded() {
        assert_eq!(title_from("  hello  "), "hello");
        assert!(title_from(&"x".repeat(100)).chars().count() <= 57);
    }

    #[test]
    fn counts_tool_calls_in_the_latest_turn_only() {
        let mut session = crate::sessions::Session {
            id: "test".into(),
            title: "test".into(),
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            messages: Vec::new(),
            checkpoints: Vec::new(),
            skill_curations: 0,
        };
        session.messages.push(Message::user("first"));
        session.messages.push(Message::tool("1", "bash", "one"));
        session.messages.push(Message::user("second"));
        session.messages.push(Message::tool("2", "bash", "two"));
        session.messages.push(Message::tool("3", "bash", "three"));
        assert_eq!(tool_calls_in_last_turn(&session), 2);
        let transcript = transcript_for_curator(&session);
        assert!(transcript.contains("second"));
        assert!(transcript.contains("three"));
    }

    #[test]
    fn schema_contains_core_tools() {
        let names = tool_schema_summary();
        for expected in [
            "bash",
            "read_file",
            "write_file",
            "edit_file",
            "web_search",
            "memory_add",
            "cron_add",
            "delegate",
        ] {
            assert!(
                names.iter().any(|name| name == expected),
                "missing {expected}"
            );
        }
    }
}
