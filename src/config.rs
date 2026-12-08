use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const APP_NAME: &str = "EXELYN AGENT";
pub const APP_HOME_DIR: &str = ".exelyn";
pub const CONFIG_SCHEMA: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    #[serde(alias = "exelyn")]
    Exelyn,
    #[serde(alias = "openrouter", alias = "open-router")]
    OpenRouter,
    #[serde(alias = "opencode", alias = "opencode-zen")]
    OpenCode,
    #[serde(alias = "kilo", alias = "kilocode")]
    Kilo,
}

impl ProviderKind {
    pub const ALL: [ProviderKind; 4] = [
        ProviderKind::Exelyn,
        ProviderKind::OpenRouter,
        ProviderKind::OpenCode,
        ProviderKind::Kilo,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ProviderKind::Exelyn => "exelyn",
            ProviderKind::OpenRouter => "openrouter",
            ProviderKind::OpenCode => "opencode",
            ProviderKind::Kilo => "kilo",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ProviderKind::Exelyn => "EXELYN Portal",
            ProviderKind::OpenRouter => "OpenRouter",
            ProviderKind::OpenCode => "OpenCode Zen",
            ProviderKind::Kilo => "Kilo Code",
        }
    }

    pub fn base_url(self) -> &'static str {
        match self {
            ProviderKind::Exelyn => "https://exelyn-ai-cloud.vercel.app/api/v1",
            ProviderKind::OpenRouter => "https://openrouter.ai/api/v1",
            ProviderKind::OpenCode => "https://opencode.ai/zen/v1",
            ProviderKind::Kilo => "https://ai-gateway.kilo.ai/api/v1",
        }
    }

    pub fn portal_url(self) -> &'static str {
        match self {
            ProviderKind::Exelyn => "https://exelyn-ai-cloud.vercel.app",
            ProviderKind::OpenRouter => "https://openrouter.ai",
            ProviderKind::OpenCode => "https://opencode.ai",
            ProviderKind::Kilo => "https://kilo.ai",
        }
    }

    pub fn key_env(self) -> &'static [&'static str] {
        match self {
            ProviderKind::Exelyn => &["EXELYN_API_KEY"],
            ProviderKind::OpenRouter => &["OPENROUTER_API_KEY"],
            ProviderKind::OpenCode => &["OPENCODE_API_KEY", "OPENCODE_ZEN_API_KEY"],
            ProviderKind::Kilo => &["KILOCODE_API_KEY", "KILO_API_KEY"],
        }
    }

    pub fn key_prefix(self) -> Option<&'static str> {
        match self {
            ProviderKind::Exelyn => Some("sk-exelyn-"),
            ProviderKind::OpenRouter => Some("sk-or-"),
            ProviderKind::OpenCode => None,
            ProviderKind::Kilo => Some("kilo_"),
        }
    }

    pub fn uses_device_flow(self) -> bool {
        matches!(self, ProviderKind::Exelyn)
    }
}

impl std::fmt::Display for ProviderKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id())
    }
}

impl FromStr for ProviderKind {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "exelyn" | "portal" => Ok(ProviderKind::Exelyn),
            "openrouter" | "open-router" => Ok(ProviderKind::OpenRouter),
            "opencode" | "opencode-zen" | "zen" => Ok(ProviderKind::OpenCode),
            "kilo" | "kilocode" | "kilo-code" => Ok(ProviderKind::Kilo),
            other => anyhow::bail!(
                "unknown provider {other:?}; use exelyn, openrouter, opencode or kilo"
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApprovalMode {
    Smart,
    Manual,
    Off,
}

impl ApprovalMode {
    pub fn cycle(self) -> Self {
        match self {
            ApprovalMode::Smart => ApprovalMode::Manual,
            ApprovalMode::Manual => ApprovalMode::Off,
            ApprovalMode::Off => ApprovalMode::Smart,
        }
    }
}

impl std::fmt::Display for ApprovalMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ApprovalMode::Smart => "smart",
            ApprovalMode::Manual => "manual",
            ApprovalMode::Off => "off",
        })
    }
}

impl FromStr for ApprovalMode {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "smart" => Ok(ApprovalMode::Smart),
            "manual" => Ok(ApprovalMode::Manual),
            "off" | "yolo" => Ok(ApprovalMode::Off),
            other => anyhow::bail!("unknown approval mode {other:?}; use smart, manual or off"),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TelegramConfig {
    #[serde(default)]
    pub bot_token: String,
    #[serde(default)]
    pub allowed_users: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_schema")]
    pub schema: u32,
    #[serde(default = "default_provider")]
    pub provider: ProviderKind,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_approval")]
    pub approval_mode: ApprovalMode,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default = "default_iterations")]
    pub max_iterations: usize,
    #[serde(default)]
    pub telegram: TelegramConfig,
}

fn default_schema() -> u32 {
    CONFIG_SCHEMA
}

fn default_provider() -> ProviderKind {
    ProviderKind::Exelyn
}

fn default_approval() -> ApprovalMode {
    ApprovalMode::Smart
}

fn default_iterations() -> usize {
    16
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema: CONFIG_SCHEMA,
            provider: ProviderKind::Exelyn,
            model: String::new(),
            api_key: String::new(),
            approval_mode: ApprovalMode::Smart,
            cwd: None,
            system_prompt: None,
            max_iterations: default_iterations(),
            telegram: TelegramConfig::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredAuth {
    pub provider: ProviderKind,
    pub access_token: String,
    #[serde(default)]
    pub token_type: String,
    #[serde(default)]
    pub saved_at: String,
}

pub fn home_root() -> PathBuf {
    if let Ok(value) = env::var("EXELYN_HOME") {
        if !value.trim().is_empty() {
            return PathBuf::from(value);
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(APP_HOME_DIR)
}

pub fn config_path(root: &Path) -> PathBuf {
    root.join("config.toml")
}

pub fn auth_path(root: &Path) -> PathBuf {
    root.join("auth.json")
}

impl Config {
    pub fn load() -> Result<Self> {
        Self::load_from(&home_root())
    }

    pub fn load_from(root: &Path) -> Result<Self> {
        let path = config_path(root);
        if !path.exists() {
            return Ok(Config::default());
        }
        let text =
            fs::read_to_string(&path).with_context(|| format!("read config {}", path.display()))?;
        let mut cfg: Config =
            toml::from_str(&text).with_context(|| format!("parse config {}", path.display()))?;
        if cfg.schema == 0 {
            cfg.schema = CONFIG_SCHEMA;
        }
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&home_root())
    }

    pub fn save_to(&self, root: &Path) -> Result<()> {
        fs::create_dir_all(root).with_context(|| format!("create {}", root.display()))?;
        let text = toml::to_string_pretty(self).context("serialize config")?;
        let path = config_path(root);
        fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn api_key(&self) -> Option<String> {
        for name in self.provider.key_env() {
            if let Ok(value) = env::var(name) {
                if !value.trim().is_empty() {
                    return Some(value.trim().to_string());
                }
            }
        }
        if !self.api_key.trim().is_empty() {
            return Some(self.api_key.trim().to_string());
        }
        self.stored_token()
    }

    pub fn stored_token(&self) -> Option<String> {
        let path = auth_path(&home_root());
        let text = fs::read_to_string(path).ok()?;
        let auth: StoredAuth = serde_json::from_str(&text).ok()?;
        if auth.provider == self.provider && !auth.access_token.trim().is_empty() {
            Some(auth.access_token)
        } else {
            None
        }
    }

    pub fn store_token(&self, token: &str) -> Result<()> {
        let root = home_root();
        fs::create_dir_all(&root)?;
        let auth = StoredAuth {
            provider: self.provider,
            access_token: token.to_string(),
            token_type: "Bearer".to_string(),
            saved_at: chrono::Utc::now().to_rfc3339(),
        };
        let path = auth_path(&root);
        fs::write(&path, serde_json::to_vec_pretty(&auth)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn workdir(&self) -> PathBuf {
        self.cwd
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    }

    pub fn provider_ready(&self) -> bool {
        self.api_key().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_catalogue_is_exactly_four() {
        assert_eq!(ProviderKind::ALL.len(), 4);
        let ids: Vec<_> = ProviderKind::ALL.iter().map(|p| p.id()).collect();
        assert_eq!(ids, vec!["exelyn", "openrouter", "opencode", "kilo"]);
    }

    #[test]
    fn approval_mode_roundtrips() {
        for mode in [ApprovalMode::Smart, ApprovalMode::Manual, ApprovalMode::Off] {
            assert_eq!(mode.to_string().parse::<ApprovalMode>().unwrap(), mode);
        }
    }

    #[test]
    fn config_roundtrips_in_temp_root() {
        let root = env::temp_dir().join(format!("exelyn-config-test-{}", uuid::Uuid::new_v4()));
        let cfg = Config {
            provider: ProviderKind::OpenRouter,
            model: "openrouter/auto".into(),
            approval_mode: ApprovalMode::Manual,
            ..Config::default()
        };
        cfg.save_to(&root).unwrap();
        let loaded = Config::load_from(&root).unwrap();
        assert_eq!(loaded.provider, ProviderKind::OpenRouter);
        assert_eq!(loaded.model, "openrouter/auto");
        assert_eq!(loaded.approval_mode, ApprovalMode::Manual);
        let _ = fs::remove_dir_all(root);
    }
}
