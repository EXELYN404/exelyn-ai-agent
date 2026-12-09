use std::collections::HashMap;
use std::io::{self, IsTerminal, Write};
use std::str::FromStr;
use std::sync::Arc;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tokio::sync::mpsc;

mod agent;
mod approvals;
mod checkpoints;
mod config;
mod cron;
mod daemon;
mod kanban;
mod mcp;
mod memory;
mod providers;
mod sessions;
mod skills;
mod telegram;
mod tools;
mod tts;
mod tui;
mod tui_cat;
mod types;
mod web;

use config::{ApprovalMode, Config, ProviderKind, APP_NAME};
use providers::{ModelInfo, ProviderClient};

#[derive(Parser, Debug)]
#[command(
    name = "exelyn",
    version,
    about = "EXELYN AGENT — autonomous terminal, web and Telegram agent"
)]
struct Cli {
    /// Open the terminal UI (default).
    #[arg(long)]
    tui: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Open the terminal UI.
    Tui,
    /// Configure a provider, model and Telegram gateway.
    Setup {
        #[arg(long)]
        provider: Option<String>,
        #[arg(long)]
        api_key: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        telegram_token: Option<String>,
        #[arg(long)]
        allowed_users: Option<String>,
        #[arg(long)]
        approval: Option<String>,
        /// Do not open the TUI after setup.
        #[arg(long)]
        no_tui: bool,
    },
    /// Connect a portal: device flow for EXELYN/Legacy, or an API key for the others.
    Portal {
        #[arg(long)]
        provider: Option<String>,
        #[arg(long)]
        api_key: Option<String>,
    },
    /// List or switch the active model.
    Model {
        model: Option<String>,
        #[arg(long)]
        list: bool,
    },
    /// Run one prompt headlessly and print the streamed reply.
    Run { prompt: Vec<String> },
    /// Run the Telegram gateway (long polling).
    Gateway,
    /// Start the local web dashboard.
    #[command(alias = "dashboard")]
    Web {
        /// Bind host. Use 0.0.0.0 for LAN/mobile access.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Bind port.
        #[arg(long, default_value_t = 9119)]
        port: u16,
        /// Do not open a browser.
        #[arg(long)]
        no_open: bool,
        /// Dashboard access token. Required automatically for non-loopback hosts.
        #[arg(long)]
        token: Option<String>,
    },
    /// Create, list or restore workspace checkpoints.
    #[command(alias = "checkpoints")]
    Checkpoint {
        #[command(subcommand)]
        command: CheckpointCommand,
    },
    /// Show persistent-memory statistics.
    Memory,
    /// List configured sub-agent roles and their tool allowlists.
    Roles,
    /// Show configured MCP servers and discovered tools.
    Mcp,
    /// List, search, inspect or validate skills.
    Skills {
        /// Search skills by name, description, tags or body.
        query: Option<String>,
        /// Show the version history for one skill.
        #[arg(long)]
        history: Option<String>,
        /// Validate one skill.
        #[arg(long)]
        validate: Option<String>,
    },
    /// Diagnose configuration, storage, MCP and external tools.
    Doctor,
}

#[derive(Subcommand, Debug)]
enum CheckpointCommand {
    /// List saved checkpoints.
    List,
    /// Snapshot the current workspace.
    Create { label: Option<String> },
    /// Restore a checkpoint. Defaults to the latest.
    Rollback {
        id: Option<String>,
        #[arg(long)]
        purge: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    match config::migrate_legacy_home() {
        Ok(true) => eprintln!("Migrated the legacy profile to ~/.exelyn (original kept)."),
        Ok(false) => {}
        Err(error) => eprintln!("warning: legacy home migration failed: {error}"),
    }
    let cli = Cli::parse();
    match cli.command {
        None | Some(Command::Tui) => ensure_tui().await,
        Some(Command::Setup {
            provider,
            api_key,
            model,
            telegram_token,
            allowed_users,
            approval,
            no_tui,
        }) => {
            setup(
                provider,
                api_key,
                model,
                telegram_token,
                allowed_users,
                approval,
                no_tui,
            )
            .await
        }
        Some(Command::Portal { provider, api_key }) => portal(provider, api_key).await,
        Some(Command::Model { model, list }) => model_command(model, list).await,
        Some(Command::Run { prompt }) => run_once(prompt.join(" ")).await,
        Some(Command::Gateway) => gateway().await,
        Some(Command::Web {
            host,
            port,
            no_open,
            token,
        }) => web::run(&host, port, no_open, token).await,
        Some(Command::Checkpoint { command }) => checkpoint_command(command).await,
        Some(Command::Memory) => memory_stats(),
        Some(Command::Roles) => roles_command(),
        Some(Command::Mcp) => mcp_command().await,
        Some(Command::Skills {
            query,
            history,
            validate,
        }) => skills_command(query, history, validate),
        Some(Command::Doctor) => doctor().await,
    }
}

async fn ensure_tui() -> Result<()> {
    let config = Config::load()?;
    if !config.provider_ready() {
        return setup(None, None, None, None, None, None, false).await;
    }
    if config.model.trim().is_empty() {
        model_command(None, false).await?;
    }
    run_tui().await
}

async fn run_tui() -> Result<()> {
    let config = Config::load()?;
    let (tx, rx) = mpsc::unbounded_channel();
    let runtime = agent::Runtime::new(config, tx.clone())?;
    runtime.clone().spawn_cron_loop();
    runtime.clone().spawn_living_daemon();
    tui::run_with(runtime, rx).await
}

async fn setup(
    provider: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
    telegram_token: Option<String>,
    allowed_users: Option<String>,
    approval: Option<String>,
    no_tui: bool,
) -> Result<()> {
    let mut cfg = Config::load()?;
    let provider_selected = provider.is_some();
    if let Some(value) = provider {
        cfg.provider = ProviderKind::from_str(&value)?;
        cfg.api_key.clear();
        cfg.model.clear();
    }
    let provider = if provider_selected {
        cfg.provider
    } else {
        choose_provider(cfg.provider)?
    };
    cfg.provider = provider;

    if let Some(key) = api_key {
        cfg.api_key = key.trim().to_string();
    } else if provider.uses_device_flow() {
        println!(
            "{}: press Enter for browser device login, or paste an API key.",
            provider.label()
        );
        let line = prompt("API key (optional): ")?;
        if line.trim().is_empty() {
            connect_portal(&mut cfg).await?;
        } else {
            cfg.api_key = line.trim().to_string();
        }
    } else {
        let key = prompt(&format!("{} API key: ", provider.label()))?;
        if key.trim().is_empty() {
            anyhow::bail!("an API key is required for {}", provider.label());
        }
        cfg.api_key = key.trim().to_string();
    }

    if !cfg.api_key.trim().is_empty()
        && !cfg.api_key.starts_with(provider.key_prefix().unwrap_or(""))
    {
        eprintln!(
            "warning: {} keys normally start with {}",
            provider.label(),
            provider.key_prefix().unwrap_or("(no prefix)")
        );
    }

    if let Some(value) = approval {
        cfg.approval_mode = ApprovalMode::from_str(&value)?;
    }
    if let Some(value) = telegram_token {
        cfg.telegram.bot_token = value.trim().to_string();
    }
    if let Some(value) = allowed_users {
        cfg.telegram.allowed_users = value
            .split(',')
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect();
    }
    cfg.save()?;

    let chosen = if let Some(model) = model {
        model
    } else {
        match list_and_choose(&cfg).await {
            Ok(model) => model,
            Err(error) => {
                eprintln!("Could not fetch models automatically: {error}");
                prompt("Model id: ")?
            }
        }
    };
    if !chosen.trim().is_empty() {
        cfg.model = chosen.trim().to_string();
        cfg.save()?;
    }
    print_summary(&cfg);
    if !no_tui && std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
        println!("\nOpening EXELYN AGENT TUI…");
        run_tui().await?;
    }
    Ok(())
}

async fn portal(provider: Option<String>, api_key: Option<String>) -> Result<()> {
    let mut cfg = Config::load()?;
    if let Some(value) = provider {
        cfg.provider = ProviderKind::from_str(&value)?;
        cfg.api_key.clear();
        cfg.model.clear();
    } else {
        cfg.provider = choose_provider(cfg.provider)?;
    }
    if let Some(key) = api_key {
        cfg.api_key = key.trim().to_string();
        cfg.save()?;
    } else if cfg.provider.uses_device_flow() {
        connect_portal(&mut cfg).await?;
    } else {
        let key = prompt(&format!("{} API key: ", cfg.provider.label()))?;
        if key.trim().is_empty() {
            anyhow::bail!("an API key is required");
        }
        cfg.api_key = key.trim().to_string();
        cfg.save()?;
    }
    if cfg.model.is_empty() {
        if let Ok(model) = list_and_choose(&cfg).await {
            if !model.trim().is_empty() {
                cfg.model = model;
                cfg.save()?;
            }
        }
    }
    print_summary(&cfg);
    Ok(())
}

async fn model_command(model: Option<String>, list: bool) -> Result<()> {
    let mut cfg = Config::load()?;
    if let Some(model) = model {
        cfg.model = model;
        cfg.save()?;
        println!("Model set to {}", cfg.model);
        return Ok(());
    }
    if list {
        let models = ProviderClient::new(&cfg)?.list_models().await?;
        for model in models {
            println!("{}{}", model.id, if model.free { "  [free]" } else { "" });
        }
        return Ok(());
    }
    let chosen = list_and_choose(&cfg).await?;
    if !chosen.trim().is_empty() {
        cfg.model = chosen.trim().to_string();
        cfg.save()?;
        println!("Model set to {}", cfg.model);
    }
    Ok(())
}

fn event_prefix(agent: &str) -> String {
    if agent == "main" {
        return String::new();
    }
    let tail = agent.rsplit('/').next().unwrap_or(agent);
    let role = tail.splitn(3, '-').nth(2).unwrap_or(tail);
    format!("[{role}] ")
}

async fn run_once(prompt: String) -> Result<()> {
    if prompt.trim().is_empty() {
        anyhow::bail!("usage: exelyn run <prompt>");
    }
    let config = Config::load()?;
    if !config.provider_ready() {
        anyhow::bail!("No provider connected. Run `exelyn setup` first.");
    }
    let (tx, mut rx) = mpsc::unbounded_channel();
    let runtime = agent::Runtime::new(config, tx)?;
    let session = runtime
        .sessions
        .create(prompt.chars().take(56).collect::<String>())
        .map(|session| session.id)
        .unwrap_or_else(|_| format!("run-{}", uuid::Uuid::new_v4()));
    let task = {
        let runtime = runtime.clone();
        let session = session.clone();
        tokio::spawn(async move { runtime.run_turn(&session, &prompt, "main").await })
    };
    let mut task = task;
    let mut tool_agents: HashMap<String, String> = HashMap::new();
    let outcome = loop {
        tokio::select! {
            event = rx.recv() => {
                let Some(event) = event else {
                    break task.await;
                };
                match event {
                    types::AgentEvent::TextDelta { agent, text } => {
                        if agent == "main" {
                            print!("{text}");
                            io::stdout().flush()?;
                        }
                    }
                    types::AgentEvent::ToolStart {
                        agent, id, name, args, ..
                    } => {
                        tool_agents.insert(id, agent.clone());
                        eprintln!("\n{}[tool] {name} {args}", event_prefix(&agent));
                    }
                    types::AgentEvent::ToolResult { id, ok, output } => {
                        let agent = tool_agents
                            .remove(&id)
                            .unwrap_or_else(|| "main".to_string());
                        let label = if ok { "ok" } else { "failed" };
                        let body = output.replace('\n', "\n  ");
                        eprintln!("{}[{label}] {body}", event_prefix(&agent));
                    }
                    types::AgentEvent::ApprovalRequest {
                        agent, id, tool, command, ..
                    } => {
                        eprintln!(
                            "{}[approval required] {tool}: {command} — denied in headless mode; run the TUI to approve",
                            event_prefix(&agent)
                        );
                        runtime.approvals.resolve(&id, false).await;
                    }
                    types::AgentEvent::AgentSpawned { agent, role } => {
                        eprintln!("{}spawned · {role}", event_prefix(&agent));
                    }
                    types::AgentEvent::AgentDone { agent, .. } => {
                        eprintln!("{}done", event_prefix(&agent));
                    }
                    types::AgentEvent::Error(error) => eprintln!("error: {error}"),
                    types::AgentEvent::Notice(text) => eprintln!("[notice] {text}"),
                    types::AgentEvent::TurnDone { .. } => {}
                    _ => {}
                }
            }
            result = &mut task => break result,
        }
    };
    println!();
    match outcome {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) => Err(error),
        Err(error) => Err(error.into()),
    }
}

fn skills_command(
    query: Option<String>,
    history: Option<String>,
    validate: Option<String>,
) -> Result<()> {
    let store = skills::SkillStore::new(config::home_root());
    if let Some(name) = history {
        println!("{}", serde_json::to_string_pretty(&store.history(&name)?)?);
        return Ok(());
    }
    if let Some(name) = validate {
        let report = store.validate(&name)?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    let found = match query.as_deref().filter(|value| !value.trim().is_empty()) {
        Some(query) => store.search(query, 20)?,
        None => store.list()?,
    };
    if found.is_empty() {
        println!("No skills installed. Ask the agent to use skill_create, or add Markdown under ~/.exelyn/skills/.");
        return Ok(());
    }
    for skill in found {
        let tags = if skill.tags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", skill.tags.join(", "))
        };
        println!(
            "{} v{}  {} uses{}{}  — {}",
            skill.name,
            skill.version,
            skill.uses,
            tags,
            if skill.assets.is_empty() {
                String::new()
            } else {
                format!("  +{} assets", skill.assets.len())
            },
            skill.description
        );
    }
    Ok(())
}

async fn checkpoint_command(command: CheckpointCommand) -> Result<()> {
    let config = Config::load()?;
    let store = checkpoints::CheckpointStore::new(config::home_root().join("checkpoints"));
    match command {
        CheckpointCommand::List => {
            let items = store.list()?;
            if items.is_empty() {
                println!("No checkpoints.");
            }
            for item in items {
                println!(
                    "{}  {}  {} files  {} bytes  {}",
                    item.id, item.label, item.files, item.bytes, item.created_at
                );
            }
        }
        CheckpointCommand::Create { label } => {
            let info = store.create(
                &config.workdir(),
                "cli",
                label.as_deref().unwrap_or("manual checkpoint"),
                config.checkpoints.max_files,
                config.checkpoints.max_bytes,
            )?;
            println!(
                "Checkpoint {} saved: {} files, {} bytes, {} skipped",
                info.id, info.files, info.bytes, info.skipped
            );
        }
        CheckpointCommand::Rollback { id, purge } => {
            let id = match id.as_deref() {
                Some("latest") | None => store
                    .latest()?
                    .map(|info| info.id)
                    .ok_or_else(|| anyhow::anyhow!("no checkpoints to restore"))?,
                Some(id) => id.to_string(),
            };
            let info = store.restore(&id, purge)?;
            println!(
                "Restored {} ({} files, purge={})",
                info.id, info.files, purge
            );
        }
    }
    Ok(())
}

fn memory_stats() -> Result<()> {
    let home = config::home_root();
    let stats = memory::MemoryStore::new(&home).stats()?;
    let mut value = serde_json::to_value(&stats)?;
    value["capsules"] =
        serde_json::json!(memory::contradiction::CapsuleStore::new(&home)?.count()?);
    value["agenda"] =
        serde_json::json!(daemon::life_assistant::LifeAssistant::new(&home)?.count()?);
    println!("{}", serde_json::to_string_pretty(&value)?);
    Ok(())
}

fn roles_command() -> Result<()> {
    let config = Config::load()?;
    for (name, role) in &config.subagents.roles {
        println!("{name}");
        println!("  {}", role.description);
        println!(
            "  tools: {}",
            if role.tools.is_empty() {
                "safe default".to_string()
            } else {
                role.tools.join(", ")
            }
        );
        println!(
            "  approval: {}  max_iterations: {}",
            role.approval
                .map(|mode| mode.to_string())
                .unwrap_or_else(|| "inherit".into()),
            role.max_iterations
                .map(|value| value.to_string())
                .unwrap_or_else(|| "inherit".into())
        );
        println!("  model: {}", role.model.as_deref().unwrap_or("inherit"));
    }
    Ok(())
}

async fn mcp_command() -> Result<()> {
    let config = Config::load()?;
    let manager = mcp::McpManager::new(config.mcp.clone());
    manager.ensure_ready().await;
    let status = manager.status().await;
    if status.is_empty() {
        println!("No MCP servers configured.");
        return Ok(());
    }
    for server in status {
        println!(
            "{}: {} ({} tools){}",
            server.name,
            if server.ok { "ok" } else { "failed" },
            server.tools,
            server
                .error
                .map(|error| format!(" — {error}"))
                .unwrap_or_default()
        );
    }
    for tool in manager.tools().await {
        println!("  {}  {}", tool.exposed, tool.description);
    }
    Ok(())
}

async fn doctor() -> Result<()> {
    let config = Config::load()?;
    let home = config::home_root();
    println!("EXELYN AGENT doctor");
    println!("home        {}", home.display());
    println!(
        "config      {}",
        config::yaml_config_path(&home)
            .exists()
            .then(|| config::yaml_config_path(&home).display().to_string())
            .or_else(|| {
                config::config_path(&home)
                    .exists()
                    .then(|| config::config_path(&home).display().to_string())
            })
            .unwrap_or_else(|| "defaults".into())
    );
    println!("provider    {}", config.provider.label());
    println!(
        "model       {}",
        if config.model.is_empty() {
            "(not selected)"
        } else {
            &config.model
        }
    );
    println!("workspace   {}", config.workdir().display());
    println!(
        "approval    {}  auto_tts={}",
        config.approval_mode, config.auto_tts
    );
    println!(
        "telegram    {}",
        if config.telegram.bot_token.is_empty() {
            "not configured"
        } else {
            "configured"
        }
    );
    let stats = memory::MemoryStore::new(&home).stats()?;
    let capsules = memory::contradiction::CapsuleStore::new(&home)?.count()?;
    let agenda = daemon::life_assistant::LifeAssistant::new(&home)?.count()?;
    println!(
        "memory      {} entries, {} files, {} bytes, {} capsules",
        stats.entries, stats.files, stats.bytes, capsules
    );
    println!("agenda      {agenda} upcoming");
    let sessions = sessions::SessionStore::new(&home).list()?.len();
    let skills = skills::SkillStore::new(&home).list()?.len();
    let cron = cron::CronStore::new(&home).list()?.len();
    println!("sessions    {sessions}");
    println!("skills      {skills}");
    println!("cron jobs   {cron}");
    let checkpoints = checkpoints::CheckpointStore::new(home.join("checkpoints")).list()?;
    println!(
        "checkpoints {} saved, {} bytes",
        checkpoints.len(),
        checkpoints.iter().map(|item| item.bytes).sum::<u64>()
    );
    let manager = mcp::McpManager::new(config.mcp.clone());
    manager.ensure_ready().await;
    let status = manager.status().await;
    if status.is_empty() {
        println!("mcp         none configured");
    }
    for server in status {
        println!(
            "mcp         {}: {}{}",
            server.name,
            if server.ok { "ok" } else { "failed" },
            server
                .error
                .map(|error| format!(" — {error}"))
                .unwrap_or_default()
        );
    }
    for binary in ["bash", "git", "ffmpeg", "mpv"] {
        println!(
            "binary      {binary}: {}",
            if in_path(binary) { "yes" } else { "no" }
        );
    }
    println!(
        "provider key {}",
        if config.provider_ready() {
            "ready"
        } else {
            "missing — run `exelyn setup`"
        }
    );
    if let Some(rss) = process_rss() {
        println!("process rss {} KiB", rss);
    }
    Ok(())
}

fn process_rss() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        line.strip_prefix("VmRSS:")
            .and_then(|value| value.split_whitespace().next())
            .and_then(|value| value.parse().ok())
    })
}

fn in_path(binary: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| {
            std::env::split_paths(&paths).any(|dir| {
                let path = dir.join(binary);
                path.is_file()
            })
        })
        .unwrap_or(false)
}

async fn gateway() -> Result<()> {
    let config = Config::load()?;
    if !config.provider_ready() {
        anyhow::bail!("No provider connected. Run `exelyn setup` first.");
    }
    let (tx, rx) = mpsc::unbounded_channel();
    let runtime = agent::Runtime::new(config, tx)?;
    runtime.clone().spawn_cron_loop();
    runtime.clone().spawn_living_daemon();
    telegram::run(runtime, rx).await
}

async fn connect_portal(cfg: &mut Config) -> Result<()> {
    let (label, code) = match cfg.provider {
        ProviderKind::Exelyn => (
            cfg.provider.label(),
            providers::start_exelyn_device(cfg).await?,
        ),
        ProviderKind::Legacy => (
            cfg.provider.label(),
            providers::start_legacy_device(cfg).await?,
        ),
        _ => anyhow::bail!(
            "{} does not use a browser device flow",
            cfg.provider.label()
        ),
    };
    println!("Open this URL to approve {label}:");
    println!("  {}", code.verification_uri_complete);
    println!("Code: {}", code.user_code);
    let _ = webbrowser::open(&code.verification_uri_complete);
    println!("Waiting for approval…");
    let access_token = match cfg.provider {
        ProviderKind::Exelyn => providers::poll_exelyn_device(cfg, &code).await?,
        ProviderKind::Legacy => providers::poll_legacy_device(cfg, &code).await?,
        _ => unreachable!(),
    };
    cfg.store_token(&access_token)?;
    cfg.api_key.clear();
    println!("{label} connected.");
    Ok(())
}

fn choose_provider(current: ProviderKind) -> Result<ProviderKind> {
    println!("Choose a provider:");
    for (index, provider) in ProviderKind::ALL.iter().enumerate() {
        let marker = if *provider == current { "*" } else { " " };
        println!(
            "  {}{}. {} ({})",
            marker,
            index + 1,
            provider.label(),
            provider.id()
        );
    }
    let answer = prompt(&format!(
        "Provider [1-5, default {}]: ",
        ProviderKind::ALL
            .iter()
            .position(|p| *p == current)
            .unwrap_or(0)
            + 1
    ))?;
    if answer.trim().is_empty() {
        return Ok(current);
    }
    let index: usize = answer.trim().parse().context("provider number")?;
    ProviderKind::ALL
        .get(index.saturating_sub(1))
        .copied()
        .ok_or_else(|| anyhow::anyhow!("provider must be 1-5"))
}

fn preferred_model_index(provider: ProviderKind, models: &[ModelInfo]) -> usize {
    if provider == ProviderKind::Kilo {
        if let Some(index) = models.iter().position(|model| model.id == "kilo-auto/free") {
            return index;
        }
    }
    models.iter().position(|model| model.free).unwrap_or(0)
}

async fn list_and_choose(cfg: &Config) -> Result<String> {
    let provider = ProviderClient::new(cfg)?;
    let models = provider.list_models().await?;
    if models.is_empty() {
        anyhow::bail!("provider returned no models");
    }
    let default = preferred_model_index(cfg.provider, &models);
    println!("Models from {}:", cfg.provider.label());
    for (index, model) in models.iter().take(40).enumerate() {
        println!(
            "  {:>2}. {:<48} {}{}",
            index + 1,
            model.id,
            model.name,
            if model.free { "  [free]" } else { "" }
        );
    }
    let answer = prompt(&format!(
        "Model [1-{}, default {}]: ",
        models.len().min(40),
        models[default].id
    ))?;
    if let Ok(index) = answer.trim().parse::<usize>() {
        if let Some(model) = models.get(index.saturating_sub(1)) {
            return Ok(model.id.clone());
        }
    }
    if !answer.trim().is_empty() {
        return Ok(answer.trim().to_string());
    }
    Ok(models[default].id.clone())
}

fn prompt(label: &str) -> Result<String> {
    print!("{label}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

fn print_summary(cfg: &Config) {
    println!("\n{APP_NAME}");
    println!("  provider  {}", cfg.provider.label());
    println!(
        "  model     {}",
        if cfg.model.is_empty() {
            "(not selected)"
        } else {
            &cfg.model
        }
    );
    println!("  approval  {}", cfg.approval_mode);
    println!(
        "  config    {}",
        config::active_config_path(&config::home_root()).display()
    );
    println!("  tui       exelyn --tui");
    println!("  telegram  exelyn gateway");
}

#[allow(dead_code)]
fn _assert_arc_send_sync() {
    fn assert<T: Send + Sync>() {}
    assert::<Arc<agent::Runtime>>();
}

#[cfg(test)]
mod tests {
    use super::event_prefix;

    #[test]
    fn prefixes_subagent_events_by_role_only() {
        assert_eq!(event_prefix("main"), "");
        assert_eq!(event_prefix("main/sub-1-researcher"), "[researcher] ");
        assert_eq!(event_prefix("main/sub-2-frontend-ui"), "[frontend-ui] ");
    }
}
