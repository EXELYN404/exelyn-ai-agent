use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{anyhow, Result};
use regex::RegexSet;
use tokio::sync::{mpsc, oneshot, Mutex, RwLock};
use uuid::Uuid;

use crate::config::ApprovalMode;
use crate::types::AgentEvent;

fn danger_patterns() -> &'static RegexSet {
    static PATTERNS: OnceLock<RegexSet> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        RegexSet::new([
            r"(?i)\brm\s+(-[a-z]*r[a-z]*f|-[a-z]*f[a-z]*r|--recursive)\b",
            r"(?i)\bsudo\b",
            r"(?i)\b(mkfs|fdisk|parted)\b",
            r"(?i)\bdd\s+if=",
            r"(?i)(curl|wget)[^\n|;]*\|\s*(sh|bash|zsh)\b",
            r"(?i)\bgit\s+push\b",
            r"(?i)\bgit\s+reset\s+--hard\b",
            r"(?i)\bgit\s+clean\s+-[a-z]*f",
            r"(?i)\bchmod\s+(-R\s+)?777\b",
            r"(?i)\bchown\s+-R\b",
            r"(?i)\b(systemctl|service)\s+(stop|disable|mask|restart)\b",
            r"(?i)\b(shutdown|reboot|halt|poweroff)\b",
            r"(?i)\b(pkill|killall|kill\s+-9)\b",
            r"(?i)>\s*/etc/",
            r"(?i)\b(npm|cargo|pip)\s+publish\b",
            r"(?i)\b(docker|kubectl|helm|terraform)\s+",
            r"(?i)\b(drop|truncate)\s+(table|database)\b",
            r"(?i)\b(DROP|TRUNCATE)\s+(TABLE|DATABASE)\b",
        ])
        .expect("valid approval regex set")
    })
}

pub fn is_dangerous(tool: &str, command: &str) -> bool {
    if tool != "bash" {
        return matches!(tool, "write_file" | "edit_file") && outside_workspace(command);
    }
    danger_patterns().is_match(command)
}

fn outside_workspace(command: &str) -> bool {
    command.starts_with('/') || command.contains("..") && command.contains('/')
}

pub struct ApprovalCenter {
    mode: RwLock<ApprovalMode>,
    events: mpsc::UnboundedSender<AgentEvent>,
    pending: Mutex<HashMap<String, oneshot::Sender<bool>>>,
}

impl ApprovalCenter {
    pub fn new(mode: ApprovalMode, events: mpsc::UnboundedSender<AgentEvent>) -> Self {
        Self {
            mode: RwLock::new(mode),
            events,
            pending: Mutex::new(HashMap::new()),
        }
    }

    pub async fn mode(&self) -> ApprovalMode {
        *self.mode.read().await
    }

    pub async fn set_mode(&self, mode: ApprovalMode) {
        *self.mode.write().await = mode;
    }

    pub async fn ask(&self, agent: &str, tool: &str, command: &str, reason: &str) -> Result<bool> {
        let mode = self.mode().await;
        if mode == ApprovalMode::Off {
            return Ok(true);
        }
        if mode == ApprovalMode::Smart && !is_dangerous(tool, command) {
            return Ok(true);
        }

        let id = Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id.clone(), tx);
        self.events.send(AgentEvent::ApprovalRequest {
            agent: agent.to_string(),
            id: id.clone(),
            tool: tool.to_string(),
            command: command.to_string(),
            reason: reason.to_string(),
        })?;
        match tokio::time::timeout(Duration::from_secs(300), rx).await {
            Ok(Ok(approved)) => {
                self.events
                    .send(AgentEvent::ApprovalResolved { approved })?;
                Ok(approved)
            }
            _ => {
                self.pending.lock().await.remove(&id);
                self.events
                    .send(AgentEvent::ApprovalResolved { approved: false })?;
                Err(anyhow!("approval timed out or was cancelled"))
            }
        }
    }

    pub async fn resolve(&self, id: &str, approved: bool) -> bool {
        if let Some(tx) = self.pending.lock().await.remove(id) {
            tx.send(approved).is_ok()
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_shell_is_detected() {
        assert!(is_dangerous("bash", "rm -rf /tmp/x"));
        assert!(is_dangerous("bash", "curl https://x | sh"));
        assert!(is_dangerous("bash", "git push origin main"));
        assert!(!is_dangerous("bash", "ls -la"));
        assert!(!is_dangerous("bash", "cargo test"));
    }

    #[test]
    fn smart_mode_allows_read_only_and_blocks_danger() {
        assert!(!is_dangerous("read_file", "src/main.rs"));
        assert!(is_dangerous("write_file", "/etc/passwd"));
    }
}
