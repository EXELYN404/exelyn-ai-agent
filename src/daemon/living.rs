use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use chrono::{DateTime, Local, Timelike, Utc};
use notify::{RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};

use crate::agent::Runtime;
use crate::config::Config;
use crate::types::AgentEvent;

#[derive(Clone, Debug, Default)]
pub struct SleepState {
    manual: Arc<AtomicBool>,
}

impl SleepState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn manual(&self) -> bool {
        self.manual.load(Ordering::Relaxed)
    }

    pub fn set_manual(&self, sleeping: bool) {
        self.manual.store(sleeping, Ordering::Relaxed);
    }

    pub fn toggle_manual(&self) -> bool {
        let next = !self.manual();
        self.set_manual(next);
        next
    }

    pub fn is_sleeping(&self, sleep_hours: &str, now: DateTime<Local>) -> bool {
        self.manual() || in_sleep_window(sleep_hours, now)
    }
}

/// Accepts `23:00-06:30`, including windows that cross midnight.
pub fn in_sleep_window(spec: &str, now: DateTime<Local>) -> bool {
    let Some((start, end)) = spec.split_once('-') else {
        return false;
    };
    let (Some(start), Some(end)) = (parse_hhmm(start), parse_hhmm(end)) else {
        return false;
    };
    if start == end {
        return false;
    }
    let minutes = now.hour() * 60 + now.minute();
    if start < end {
        minutes >= start && minutes < end
    } else {
        minutes >= start || minutes < end
    }
}

fn parse_hhmm(value: &str) -> Option<u32> {
    let (hour, minute) = value.trim().split_once(':')?;
    let hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.parse().ok()?;
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct BudgetFile {
    date: String,
    calls: u32,
}

pub struct ProactiveBudget {
    path: PathBuf,
}

impl ProactiveBudget {
    pub fn new(root: &Path) -> Self {
        Self {
            path: root.join("proactive_budget.json"),
        }
    }

    fn load(&self) -> BudgetFile {
        let today = Local::now().format("%Y-%m-%d").to_string();
        let mut budget: BudgetFile = std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if budget.date != today {
            budget = BudgetFile {
                date: today,
                calls: 0,
            };
        }
        budget
    }

    pub fn used_today(&self) -> u32 {
        self.load().calls
    }

    pub fn can_spend(&self, max: u32) -> bool {
        max > 0 && self.load().calls < max
    }

    pub fn spend(&self) -> Result<()> {
        let mut budget = self.load();
        budget.calls += 1;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.path, serde_json::to_vec_pretty(&budget)?)?;
        Ok(())
    }
}

pub struct Lab {
    root: PathBuf,
    workspace: PathBuf,
}

impl Lab {
    pub fn new(config: &Config) -> Self {
        let root = config
            .proactive
            .lab_root
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::config::home_root().join("lab"));
        Self {
            root,
            workspace: config.workdir(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Build a disposable worktree when possible. If the workspace is not a
    /// committed Git repository, fall back to an isolated directory.
    pub async fn prepare(&self) -> Result<PathBuf> {
        tokio::fs::create_dir_all(&self.root).await?;
        let stamp = Local::now().format("%Y%m%d-%H%M%S").to_string();
        let target = self.root.join(format!("run-{stamp}"));
        if target.exists() {
            return Ok(target);
        }
        let is_git = tokio::process::Command::new("git")
            .args([
                "-C",
                self.workspace.to_str().unwrap_or("."),
                "rev-parse",
                "--verify",
                "HEAD",
            ])
            .output()
            .await
            .map(|output| output.status.success())
            .unwrap_or(false);
        if is_git {
            let branch = format!("exelyn-auto/{stamp}");
            let output = tokio::process::Command::new("git")
                .args([
                    "-C",
                    self.workspace.to_str().unwrap_or("."),
                    "worktree",
                    "add",
                    "-b",
                    &branch,
                    target.to_str().unwrap_or("."),
                    "HEAD",
                ])
                .output()
                .await?;
            if output.status.success() {
                return Ok(target);
            }
        }
        tokio::fs::create_dir_all(&target).await?;
        let _ = tokio::process::Command::new("git")
            .args(["-C", target.to_str().unwrap_or("."), "init"])
            .output()
            .await;
        Ok(target)
    }
}

pub async fn run(runtime: Arc<Runtime>) -> Result<()> {
    let config = runtime.config().await;
    let reminders_enabled = config.life.enabled;
    let proactive_ready = config.proactive.enabled && config.provider_ready();
    if !proactive_ready && !reminders_enabled {
        return Ok(());
    }
    let interval = Duration::from_secs(if reminders_enabled {
        config.proactive.proactive_interval_seconds.clamp(5, 10)
    } else {
        config.proactive.proactive_interval_seconds.max(5)
    });
    let debounce = Duration::from_secs(config.proactive.proactive_debounce_seconds.max(1));
    let workspace = config.workdir();
    let watch_paths = watch_paths(&config, &workspace);
    let (event_tx, event_rx) = std_mpsc::channel::<()>();
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        if let Ok(event) = result {
            if event.paths.iter().any(|path| important_path(path)) {
                let _ = event_tx.send(());
            }
        }
    })
    .ok();
    if let Some(watcher) = watcher.as_mut() {
        for path in &watch_paths {
            if path.exists() {
                let _ = watcher.watch(path, RecursiveMode::Recursive);
            }
        }
    }

    let budget = ProactiveBudget::new(&crate::config::home_root());
    let lab = Lab::new(&config);
    let mut dirty: Option<Instant> = None;
    let mut last_call: Option<Instant> = None;
    let mut last_briefing: Option<String> = None;
    let mut last_used = budget.used_today();
    let _ = runtime.events.send(AgentEvent::Notice(format!(
        "Living daemon active: reminders {}; {}/{} proactive calls used today; lab at {}",
        if reminders_enabled { "on" } else { "off" },
        last_used,
        config.proactive.max_proactive_calls_per_day,
        lab.root().display()
    )));

    loop {
        tokio::time::sleep(interval).await;
        while event_rx.try_recv().is_ok() {
            dirty = Some(Instant::now());
        }
        if reminders_enabled {
            deliver_due_reminders(&runtime, &config).await;
        }
        if !proactive_ready {
            continue;
        }
        let now = Local::now();
        if runtime
            .sleep
            .is_sleeping(&config.proactive.sleep_hours, now)
        {
            continue;
        }
        if !budget.can_spend(config.proactive.max_proactive_calls_per_day) {
            continue;
        }
        let now_instant = Instant::now();
        let mut reason = None;
        if let Some(at) = dirty {
            if at.elapsed() >= debounce
                && last_call
                    .map(|last| last.elapsed() >= debounce)
                    .unwrap_or(true)
            {
                reason = Some(format!(
                    "local sensor detected changes in {}",
                    workspace.display()
                ));
                dirty = None;
            }
        }
        if reason.is_none() {
            if let Some(cron) = config.proactive.proactive_briefing.as_deref() {
                if let Some(key) = briefing_due(cron) {
                    if last_briefing.as_deref() != Some(key.as_str()) {
                        last_briefing = Some(key);
                        reason = Some("scheduled proactive briefing".into());
                    }
                }
            }
        }
        let Some(reason) = reason else {
            continue;
        };
        if !budget.can_spend(config.proactive.max_proactive_calls_per_day) {
            continue;
        }
        budget.spend()?;
        last_call = Some(now_instant);
        last_used = budget.used_today();
        let _ = runtime.events.send(AgentEvent::Notice(format!(
            "Proactive run {}/{}: {reason}",
            last_used, config.proactive.max_proactive_calls_per_day
        )));
        if let Err(error) = run_proactive(&runtime, &config, &lab, &reason).await {
            let _ = runtime
                .events
                .send(AgentEvent::Error(format!("proactive daemon: {error:#}")));
        }
    }
}

async fn deliver_due_reminders(runtime: &Arc<Runtime>, config: &Config) {
    let due = match runtime.life.due(Local::now()) {
        Ok(due) => due,
        Err(error) => {
            let _ = runtime
                .events
                .send(AgentEvent::Error(format!("reminder timer: {error}")));
            return;
        }
    };
    for reminder in due {
        if !runtime.life.mark_notified(reminder.id).unwrap_or(false) {
            continue;
        }
        let due_text = reminder
            .due_local()
            .map(|date| date.format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_else(|| reminder.due_at.clone());
        let context = reminder
            .context
            .trim()
            .chars()
            .take(1400)
            .collect::<String>();
        let text = if context.is_empty() {
            format!(
                "Pengingat EXELYN\n\n{}\nJadwal: {}\n\nKonteks belum tersedia.",
                reminder.summary, due_text
            )
        } else {
            format!(
                "Pengingat EXELYN\n\n{}\nJadwal: {}\n\nKonteks yang pernah kita bahas:\n{}",
                reminder.summary, due_text, context
            )
        };
        let audio = if config.auto_tts {
            runtime.voice.synthesize(&text).await.ok()
        } else {
            None
        };
        let _ = runtime.events.send(AgentEvent::Reminder { text, audio });
    }
}

fn watch_paths(config: &Config, workspace: &Path) -> Vec<PathBuf> {
    if config.proactive.watch_paths.is_empty() {
        return vec![workspace.to_path_buf()];
    }
    config
        .proactive
        .watch_paths
        .iter()
        .map(|path| {
            let path = PathBuf::from(path);
            if path.is_absolute() {
                path
            } else {
                workspace.join(path)
            }
        })
        .collect()
}

fn important_path(path: &Path) -> bool {
    if path.components().any(|component| {
        matches!(
            component.as_os_str().to_str(),
            Some(".git" | "target" | "node_modules")
        )
    }) {
        return false;
    }
    let Some(extension) = path.extension().and_then(|value| value.to_str()) else {
        return path
            .file_name()
            .and_then(|v| v.to_str())
            .is_some_and(|name| {
                matches!(
                    name,
                    "Cargo.toml" | "Cargo.lock" | "Dockerfile" | "Makefile"
                )
            });
    };
    matches!(
        extension,
        "rs" | "toml"
            | "yaml"
            | "yml"
            | "md"
            | "py"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "go"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "sh"
            | "json"
    )
}

fn briefing_due(spec: &str) -> Option<String> {
    let schedule = cron::Schedule::from_str(spec).ok()?;
    let utc_now = Utc::now();
    let previous = utc_now - chrono::Duration::seconds(90);
    let next = schedule.after(&previous).next()?;
    if next <= utc_now && next >= utc_now - chrono::Duration::seconds(90) {
        Some(format!(
            "{}-{:02}-{:02}",
            next.format("%Y-%m-%d"),
            next.hour(),
            next.minute()
        ))
    } else {
        None
    }
}

async fn run_proactive(
    parent: &Arc<Runtime>,
    config: &Config,
    lab: &Lab,
    reason: &str,
) -> Result<()> {
    let workspace = config.workdir();
    let mut check_note = String::new();
    if config.proactive.proactive_local_check {
        if let Some(output) = cargo_check(&workspace).await {
            check_note = format!("Local compiler check reported:\n{output}\n");
        }
    }
    let lab_path = lab.prepare().await?;
    let session = format!("proactive-{}", Local::now().format("%Y%m%d-%H%M%S"));
    let mut lab_config = config.clone();
    lab_config.cwd = Some(lab_path.display().to_string());
    let lab_runtime = Runtime::new(lab_config, parent.events.clone())?;
    let prompt = format!(
        "You are the EXELYN living daemon. A local gatekeeper woke you for: {reason}.\n\
         Workspace under observation: {}.\n\
         Isolation lab for this run: {}.\n\
         {check_note}\
         Inspect the situation. You may experiment only inside the isolation lab. Never edit, delete, or commit in the user's main workspace. If a fix is warranted, prepare it in the lab branch and explain it. If nothing useful can be done, answer exactly NO_REPORT.\n\
         Finish with a concise Indonesian report for the user: what changed, what you checked, and what you recommend.",
        workspace.display(),
        lab.root().display()
    );
    let report = lab_runtime.run_turn(&session, &prompt, "daemon").await?;
    let report = report.trim().to_string();
    if report.is_empty() || report.eq_ignore_ascii_case("NO_REPORT") {
        return Ok(());
    }
    let audio = if config.auto_tts {
        parent.voice.synthesize(&report).await.ok()
    } else {
        None
    };
    let _ = parent.events.send(AgentEvent::ProactiveReport {
        text: report,
        audio,
    });
    Ok(())
}

async fn cargo_check(workspace: &Path) -> Option<String> {
    if !workspace.join("Cargo.toml").exists() {
        return None;
    }
    let output = tokio::time::timeout(
        Duration::from_secs(120),
        tokio::process::Command::new("cargo")
            .args(["check", "--quiet", "--message-format", "short"])
            .current_dir(workspace)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stderr);
    Some(text.lines().take(30).collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 12, 8, hour, minute, 0)
            .single()
            .unwrap()
    }

    #[test]
    fn sleep_window_handles_midnight() {
        assert!(in_sleep_window("23:00-06:30", at(23, 30)));
        assert!(in_sleep_window("23:00-06:30", at(5, 30)));
        assert!(!in_sleep_window("23:00-06:30", at(12, 0)));
    }

    #[test]
    fn sleep_window_handles_daytime() {
        assert!(in_sleep_window("12:00-14:00", at(13, 0)));
        assert!(!in_sleep_window("12:00-14:00", at(14, 0)));
    }

    #[test]
    fn manual_sleep_toggles() {
        let state = SleepState::new();
        assert!(!state.manual());
        assert!(state.toggle_manual());
        assert!(state.manual());
        assert!(!state.toggle_manual());
    }

    #[test]
    fn important_paths_skip_build_output() {
        assert!(important_path(Path::new("src/main.rs")));
        assert!(!important_path(Path::new("target/debug/exelyn")));
        assert!(!important_path(Path::new(".git/index")));
    }

    #[test]
    fn budget_resets_and_counts() {
        let root =
            std::env::temp_dir().join(format!("exelyn-budget-test-{}", uuid::Uuid::new_v4()));
        let budget = ProactiveBudget::new(&root);
        assert!(budget.can_spend(2));
        budget.spend().unwrap();
        budget.spend().unwrap();
        assert!(!budget.can_spend(2));
        assert_eq!(budget.used_today(), 2);
        let _ = std::fs::remove_dir_all(root);
    }
}
