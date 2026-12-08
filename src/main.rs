use std::io::{self, Write};
use std::str::FromStr;
use std::sync::Arc;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tokio::sync::mpsc;

mod agent;
mod approvals;
mod config;
mod cron;
mod daemon;
mod memory;
mod providers;
mod sessions;
mod skills;
mod telegram;
mod tools;
mod tts;
mod tui;
mod types;

use config::{ApprovalMode, Config, ProviderKind, APP_NAME};
use providers::ProviderClient;

#[derive(Parser, Debug)]
#[command(
    name = "exelyn",
    version,
    about = "EXELYN AGENT — autonomous terminal and Telegram agent"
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
    },
    /// Connect a portal: EXELYN device flow, or an API key for the other three.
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
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        None | Some(Command::Tui) => run_tui().await,
        Some(Command::Setup {
            provider,
            api_key,
            model,
            telegram_token,
            allowed_users,
            approval,
        }) => {
            setup(
                provider,
                api_key,
                model,
                telegram_token,
                allowed_users,
                approval,
            )
            .await
        }
        Some(Command::Portal { provider, api_key }) => portal(provider, api_key).await,
        Some(Command::Model { model, list }) => model_command(model, list).await,
        Some(Command::Run { prompt }) => run_once(prompt.join(" ")).await,
        Some(Command::Gateway) => gateway().await,
    }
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
            "EXELYN Portal: press Enter for browser device login, or paste an sk-exelyn- API key."
        );
        let line = prompt("API key (optional): ")?;
        if line.trim().is_empty() {
            connect_exelyn(&mut cfg).await?;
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
        connect_exelyn(&mut cfg).await?;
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
            println!("{}", model.id);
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
    while let Some(event) = rx.recv().await {
        match event {
            types::AgentEvent::TextDelta { text, .. } => {
                print!("{text}");
                io::stdout().flush()?;
            }
            types::AgentEvent::ToolStart { name, args, .. } => {
                eprintln!("\n[tool] {name} {args}");
            }
            types::AgentEvent::ToolResult { ok, output, .. } => {
                eprintln!("[{}] {output}", if ok { "ok" } else { "failed" });
            }
            types::AgentEvent::Error(error) => eprintln!("error: {error}"),
            types::AgentEvent::TurnDone { agent } if agent == "main" => break,
            _ => {}
        }
    }
    println!();
    match task.await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) => Err(error),
        Err(error) => Err(error.into()),
    }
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

async fn connect_exelyn(cfg: &mut Config) -> Result<()> {
    let code = providers::start_exelyn_device(cfg).await?;
    println!("Open this URL to approve EXELYN AGENT:");
    println!("  {}", code.verification_uri_complete);
    println!("Code: {}", code.user_code);
    let _ = webbrowser::open(&code.verification_uri_complete);
    println!("Waiting for approval…");
    let token = providers::poll_exelyn_device(cfg, &code).await?;
    cfg.store_token(&token)?;
    cfg.api_key.clear();
    println!("EXELYN Portal connected.");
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
        "Provider [1-4, default {}]: ",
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
        .ok_or_else(|| anyhow::anyhow!("provider must be 1-4"))
}

async fn list_and_choose(cfg: &Config) -> Result<String> {
    let provider = ProviderClient::new(cfg)?;
    let models = provider.list_models().await?;
    if models.is_empty() {
        anyhow::bail!("provider returned no models");
    }
    println!("Models from {}:", cfg.provider.label());
    for (index, model) in models.iter().take(40).enumerate() {
        println!("  {:>2}. {:<48} {}", index + 1, model.id, model.name);
    }
    let answer = prompt(&format!("Model [1-{}]: ", models.len().min(40)))?;
    if let Ok(index) = answer.trim().parse::<usize>() {
        if let Some(model) = models.get(index.saturating_sub(1)) {
            return Ok(model.id.clone());
        }
    }
    if !answer.trim().is_empty() {
        return Ok(answer.trim().to_string());
    }
    Ok(models[0].id.clone())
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
        config::home_root().join("config.toml").display()
    );
    println!("  tui       exelyn --tui");
    println!("  telegram  exelyn gateway");
}

#[allow(dead_code)]
fn _assert_arc_send_sync() {
    fn assert<T: Send + Sync>() {}
    assert::<Arc<agent::Runtime>>();
}
