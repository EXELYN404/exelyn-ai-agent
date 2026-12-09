use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result};
use serde::{Deserialize, Deserializer, Serialize};

pub const APP_NAME: &str = "EXELYN AGENT";
pub const APP_HOME_DIR: &str = ".exelyn";
pub const CONFIG_SCHEMA: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    Exelyn,
    Legacy,
    OpenRouter,
    OpenCode,
    Kilo,
}

fn deserialize_provider<'de, D>(deserializer: D) -> std::result::Result<ProviderKind, D::Error>
where
    D: Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    ProviderKind::from_str(&value).map_err(serde::de::Error::custom)
}

impl ProviderKind {
    pub const ALL: [ProviderKind; 5] = [
        ProviderKind::Exelyn,
        ProviderKind::OpenRouter,
        ProviderKind::OpenCode,
        ProviderKind::Kilo,
        ProviderKind::Legacy,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ProviderKind::Exelyn => "exelyn",
            ProviderKind::Legacy => "legacy",
            ProviderKind::OpenRouter => "openrouter",
            ProviderKind::OpenCode => "opencode",
            ProviderKind::Kilo => "kilo",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ProviderKind::Exelyn => "EXELYN Portal",
            ProviderKind::Legacy => "Legacy Portal",
            ProviderKind::OpenRouter => "OpenRouter",
            ProviderKind::OpenCode => "OpenCode Zen",
            ProviderKind::Kilo => "Kilo Code",
        }
    }

    pub fn base_url(self) -> &'static str {
        match self {
            ProviderKind::Exelyn => "https://exelyn-ai-cloud.vercel.app/api/v1",
            ProviderKind::Legacy => concat!("https://inference-api.nous", "research.com/v1"),
            ProviderKind::OpenRouter => "https://openrouter.ai/api/v1",
            ProviderKind::OpenCode => "https://opencode.ai/zen/v1",
            ProviderKind::Kilo => "https://ai-gateway.kilo.ai/api/v1",
        }
    }

    pub fn portal_url(self) -> &'static str {
        match self {
            ProviderKind::Exelyn => "https://exelyn-ai-cloud.vercel.app",
            ProviderKind::Legacy => concat!("https://portal.nous", "research.com"),
            ProviderKind::OpenRouter => "https://openrouter.ai",
            ProviderKind::OpenCode => "https://opencode.ai",
            ProviderKind::Kilo => "https://kilo.ai",
        }
    }

    pub fn key_env(self) -> &'static [&'static str] {
        match self {
            ProviderKind::Exelyn => &["EXELYN_API_KEY"],
            ProviderKind::Legacy => &[
                "LEGACY_API_KEY",
                "NOUS_API_KEY",
                concat!("HER", "MES_API_KEY"),
            ],
            ProviderKind::OpenRouter => &["OPENROUTER_API_KEY"],
            ProviderKind::OpenCode => &["OPENCODE_API_KEY", "OPENCODE_ZEN_API_KEY"],
            ProviderKind::Kilo => &["KILOCODE_API_KEY", "KILO_API_KEY"],
        }
    }

    pub fn key_prefix(self) -> Option<&'static str> {
        match self {
            ProviderKind::Exelyn => Some("sk-exelyn-"),
            ProviderKind::Legacy => None,
            ProviderKind::OpenRouter => Some("sk-or-"),
            ProviderKind::OpenCode => None,
            ProviderKind::Kilo => Some("kilo_"),
        }
    }

    pub fn uses_device_flow(self) -> bool {
        matches!(self, ProviderKind::Exelyn | ProviderKind::Legacy)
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
        let normalized = value.trim().to_ascii_lowercase();
        if normalized == concat!("her", "mes") {
            return Ok(ProviderKind::Legacy);
        }
        match normalized.as_str() {
            "exelyn" | "portal" => Ok(ProviderKind::Exelyn),
            "legacy" | "nous" | "nous-portal" => Ok(ProviderKind::Legacy),
            "openrouter" | "open-router" => Ok(ProviderKind::OpenRouter),
            "opencode" | "opencode-zen" | "zen" => Ok(ProviderKind::OpenCode),
            "kilo" | "kilocode" | "kilo-code" => Ok(ProviderKind::Kilo),
            other => anyhow::bail!(
                "unknown provider {other:?}; use exelyn, legacy, openrouter, opencode or kilo"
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
pub struct McpServerConfig {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_mcp_timeout")]
    pub timeout_secs: u64,
    #[serde(default)]
    pub read_only: bool,
}

impl Default for McpServerConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            command: String::new(),
            args: Vec::new(),
            env: BTreeMap::new(),
            enabled: true,
            timeout_secs: default_mcp_timeout(),
            read_only: false,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct McpConfig {
    #[serde(default)]
    pub servers: Vec<McpServerConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoleConfig {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub approval: Option<ApprovalMode>,
    #[serde(default = "default_true")]
    pub allow_delegate: bool,
    #[serde(default)]
    pub max_iterations: Option<usize>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
}

impl Default for RoleConfig {
    fn default() -> Self {
        Self {
            description: "General delegated task; safe read-only tools by default.".into(),
            tools: Vec::new(),
            approval: None,
            allow_delegate: false,
            max_iterations: None,
            model: None,
            system_prompt: None,
        }
    }
}

impl RoleConfig {
    pub fn allows(&self, tool: &str) -> bool {
        if self.tools.is_empty() {
            return matches!(
                tool,
                "read_file"
                    | "list_dir"
                    | "search_files"
                    | "memory_search"
                    | "session_search"
                    | "skill_list"
                    | "skill_view"
                    | "skill_search"
                    | "memory_stats"
                    | "checkpoint_list"
                    | "todo_write"
            );
        }
        self.tools.iter().any(|allowed| allowed == tool)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubagentConfig {
    #[serde(default = "default_roles")]
    pub roles: BTreeMap<String, RoleConfig>,
}

impl Default for SubagentConfig {
    fn default() -> Self {
        Self {
            roles: default_roles(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckpointConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_checkpoint_files")]
    pub max_files: usize,
    #[serde(default = "default_checkpoint_bytes")]
    pub max_bytes: u64,
}

impl Default for CheckpointConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_files: default_checkpoint_files(),
            max_bytes: default_checkpoint_bytes(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LifeConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for LifeConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkillsConfig {
    #[serde(default = "default_true")]
    pub auto_curate: bool,
    #[serde(default = "default_curator_min_tools")]
    pub min_tool_calls: usize,
    #[serde(default = "default_curator_max_per_session")]
    pub max_curations_per_session: usize,
    #[serde(default)]
    pub curator_model: Option<String>,
}

impl Default for SkillsConfig {
    fn default() -> Self {
        Self {
            auto_curate: true,
            min_tool_calls: default_curator_min_tools(),
            max_curations_per_session: default_curator_max_per_session(),
            curator_model: None,
        }
    }
}

fn default_curator_min_tools() -> usize {
    3
}

fn default_curator_max_per_session() -> usize {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProactiveConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_proactive_calls")]
    pub max_proactive_calls_per_day: u32,
    #[serde(default = "default_sleep_hours")]
    pub sleep_hours: String,
    #[serde(default)]
    pub watch_paths: Vec<String>,
    #[serde(default = "default_proactive_interval", alias = "interval_seconds")]
    pub proactive_interval_seconds: u64,
    #[serde(default = "default_proactive_debounce", alias = "debounce_seconds")]
    pub proactive_debounce_seconds: u64,
    #[serde(default, alias = "briefing")]
    pub proactive_briefing: Option<String>,
    #[serde(default = "default_true", alias = "local_check")]
    pub proactive_local_check: bool,
    #[serde(default)]
    pub lab_root: Option<String>,
}

impl Default for ProactiveConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_proactive_calls_per_day: default_proactive_calls(),
            sleep_hours: default_sleep_hours(),
            watch_paths: Vec::new(),
            proactive_interval_seconds: default_proactive_interval(),
            proactive_debounce_seconds: default_proactive_debounce(),
            proactive_briefing: None,
            proactive_local_check: true,
            lab_root: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ModelValue {
    Text(String),
    Detailed(ModelDetails),
}

#[derive(Deserialize)]
struct ModelDetails {
    #[serde(default)]
    default: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    slug: Option<String>,
}

fn deserialize_model<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(match ModelValue::deserialize(deserializer)? {
        ModelValue::Text(value) => value,
        ModelValue::Detailed(details) => details
            .default
            .or(details.name)
            .or(details.id)
            .or(details.model)
            .or(details.slug)
            .unwrap_or_default(),
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_schema")]
    pub schema: u32,
    #[serde(
        default = "default_provider",
        deserialize_with = "deserialize_provider"
    )]
    pub provider: ProviderKind,
    #[serde(default, deserialize_with = "deserialize_model")]
    pub model: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_approval")]
    pub approval_mode: ApprovalMode,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub goal: Option<String>,
    #[serde(default = "default_iterations")]
    pub max_iterations: usize,
    #[serde(default)]
    pub telegram: TelegramConfig,
    #[serde(default)]
    pub auto_tts: bool,
    #[serde(default = "default_tts_voice")]
    pub tts_voice: String,
    #[serde(default)]
    pub mcp: McpConfig,
    #[serde(default)]
    pub subagents: SubagentConfig,
    #[serde(default)]
    pub checkpoints: CheckpointConfig,
    #[serde(default)]
    pub skills: SkillsConfig,
    #[serde(default)]
    pub life: LifeConfig,
    #[serde(flatten, default)]
    pub proactive: ProactiveConfig,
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

fn default_true() -> bool {
    true
}

fn default_proactive_calls() -> u32 {
    8
}

fn default_sleep_hours() -> String {
    "23:00-06:30".into()
}

fn default_proactive_interval() -> u64 {
    30
}

fn default_proactive_debounce() -> u64 {
    20
}

fn default_tts_voice() -> String {
    crate::tts::default_voice().to_string()
}

fn default_mcp_timeout() -> u64 {
    30
}

fn default_checkpoint_files() -> usize {
    4_000
}

fn default_checkpoint_bytes() -> u64 {
    25 * 1024 * 1024
}

fn role(description: &str, tools: &[&str], allow_delegate: bool) -> RoleConfig {
    RoleConfig {
        description: description.into(),
        tools: tools.iter().map(|tool| (*tool).to_string()).collect(),
        approval: None,
        allow_delegate,
        max_iterations: None,
        model: None,
        system_prompt: None,
    }
}

fn default_roles() -> BTreeMap<String, RoleConfig> {
    let read_only = &[
        "read_file",
        "list_dir",
        "search_files",
        "memory_search",
        "session_search",
        "skill_list",
        "skill_view",
        "skill_search",
        "memory_stats",
        "checkpoint_list",
        "todo_write",
    ];
    let mut roles = BTreeMap::new();
    roles.insert(
        "researcher".into(),
        role(
            "Research the workspace and the web; do not modify it.",
            &[
                "read_file",
                "list_dir",
                "search_files",
                "web_search",
                "web_fetch",
                "memory_search",
                "session_search",
                "skill_list",
                "skill_view",
                "skill_search",
                "todo_write",
            ],
            false,
        ),
    );
    roles.insert(
        "coder".into(),
        role(
            "Implement changes and run focused tests.",
            &[
                "bash",
                "read_file",
                "write_file",
                "edit_file",
                "list_dir",
                "search_files",
                "memory_stats",
                "checkpoint_create",
                "checkpoint_list",
                "skill_search",
                "todo_write",
            ],
            false,
        ),
    );
    roles.insert(
        "reviewer".into(),
        role(
            "Review code and report risks without editing.",
            read_only,
            false,
        ),
    );
    roles.insert(
        "planner".into(),
        role(
            "Break a goal into verifiable steps without editing.",
            read_only,
            false,
        ),
    );
    roles.insert(
        "ops".into(),
        role(
            "Run safe operational commands and inspect the environment.",
            &[
                "bash",
                "read_file",
                "list_dir",
                "search_files",
                "memory_stats",
                "checkpoint_list",
                "todo_write",
            ],
            false,
        ),
    );
    roles.insert(
        "specialist".into(),
        role(
            "Handle a narrow independent task with the safe default toolset.",
            read_only,
            false,
        ),
    );
    roles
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
            goal: None,
            max_iterations: default_iterations(),
            telegram: TelegramConfig::default(),
            auto_tts: false,
            tts_voice: default_tts_voice(),
            mcp: McpConfig::default(),
            subagents: SubagentConfig::default(),
            checkpoints: CheckpointConfig::default(),
            skills: SkillsConfig::default(),
            life: LifeConfig::default(),
            proactive: ProactiveConfig::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredAuth {
    #[serde(deserialize_with = "deserialize_provider")]
    pub provider: ProviderKind,
    pub access_token: String,
    #[serde(default)]
    pub token_type: String,
    #[serde(default)]
    pub saved_at: String,
}

/// Copy the legacy home into `~/.exelyn` once, without deleting the original.
/// Only user-facing state is copied; caches and package environments are left behind.
pub fn migrate_legacy_home() -> Result<bool> {
    if env::var("EXELYN_HOME")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
    {
        return Ok(false);
    }
    let Some(home) = dirs::home_dir() else {
        return Ok(false);
    };
    let legacy = home.join(format!(".{}", concat!("her", "mes")));
    let target = home_root();
    if !legacy.is_dir() || target == legacy {
        return Ok(false);
    }
    fs::create_dir_all(&target).with_context(|| format!("create {}", target.display()))?;
    let mut migrated = false;
    for name in [
        "config.yaml",
        "config.yml",
        "config.toml",
        ".env",
        "auth.json",
        "SOUL.md",
        "USER.md",
        "MEMORY.md",
        "AGENTS.md",
        "state.db",
    ] {
        let source = legacy.join(name);
        let destination = target.join(name);
        if source.is_file() && !destination.exists() {
            fs::copy(&source, &destination)
                .with_context(|| format!("migrate {}", source.display()))?;
            migrated = true;
        }
    }
    for name in [
        "skills",
        "memory",
        "sessions",
        "cron",
        "checkpoints",
        "logs",
        "worktrees",
        "lab",
    ] {
        migrated |= copy_missing_tree(&legacy.join(name), &target.join(name))?;
    }
    Ok(migrated)
}

fn copy_missing_tree(source: &Path, destination: &Path) -> Result<bool> {
    if !source.is_dir() {
        return Ok(false);
    }
    fs::create_dir_all(destination).with_context(|| format!("create {}", destination.display()))?;
    let mut copied = false;
    for entry in fs::read_dir(source).with_context(|| format!("read {}", source.display()))? {
        let entry = entry?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        let metadata = fs::symlink_metadata(&from)?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            copied |= copy_missing_tree(&from, &to)?;
        } else if metadata.is_file() && !to.exists() {
            fs::copy(&from, &to).with_context(|| format!("migrate {}", from.display()))?;
            copied = true;
        }
    }
    Ok(copied)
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

pub fn yaml_config_path(root: &Path) -> PathBuf {
    root.join("config.yaml")
}

fn existing_config_path(root: &Path) -> Option<PathBuf> {
    let yaml = yaml_config_path(root);
    if yaml.exists() {
        return Some(yaml);
    }
    let yml = root.join("config.yml");
    if yml.exists() {
        return Some(yml);
    }
    let toml = config_path(root);
    toml.exists().then_some(toml)
}

pub fn active_config_path(root: &Path) -> PathBuf {
    existing_config_path(root).unwrap_or_else(|| config_path(root))
}

pub fn auth_path(root: &Path) -> PathBuf {
    root.join("auth.json")
}

pub fn credentials_path(root: &Path) -> PathBuf {
    root.join("credentials.json")
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ProviderTokens {
    #[serde(default)]
    tokens: BTreeMap<String, String>,
}

impl Config {
    pub fn load() -> Result<Self> {
        Self::load_from(&home_root())
    }

    pub fn load_from(root: &Path) -> Result<Self> {
        let Some(path) = existing_config_path(root) else {
            return Ok(Config::default());
        };
        let text =
            fs::read_to_string(&path).with_context(|| format!("read config {}", path.display()))?;
        let mut cfg: Config = if path.extension().and_then(|v| v.to_str()) == Some("yaml")
            || path.extension().and_then(|v| v.to_str()) == Some("yml")
        {
            serde_yaml::from_str(&text)
                .with_context(|| format!("parse YAML config {}", path.display()))?
        } else {
            toml::from_str(&text)
                .with_context(|| format!("parse TOML config {}", path.display()))?
        };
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
        let path = active_config_path(root);
        let text = if path.extension().and_then(|v| v.to_str()) == Some("yaml")
            || path.extension().and_then(|v| v.to_str()) == Some("yml")
        {
            serde_yaml::to_string(self).context("serialize YAML config")?
        } else {
            toml::to_string_pretty(self).context("serialize TOML config")?
        };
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
        let root = home_root();
        if let Ok(text) = fs::read_to_string(credentials_path(&root)) {
            if let Ok(store) = serde_json::from_str::<ProviderTokens>(&text) {
                if let Some(token) = store.tokens.get(self.provider.id()) {
                    if !token.trim().is_empty() {
                        return Some(token.clone());
                    }
                }
            }
        }
        let text = fs::read_to_string(auth_path(&root)).ok()?;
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
        let path = credentials_path(&root);
        let mut store = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<ProviderTokens>(&text).ok())
            .unwrap_or_default();
        store
            .tokens
            .insert(self.provider.id().to_string(), token.to_string());
        fs::write(&path, serde_json::to_vec_pretty(&store)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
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
    fn provider_catalogue_includes_every_portal() {
        assert_eq!(ProviderKind::ALL.len(), 5);
        let ids: Vec<_> = ProviderKind::ALL.iter().map(|p| p.id()).collect();
        assert_eq!(
            ids,
            vec!["exelyn", "openrouter", "opencode", "kilo", "legacy"]
        );
    }

    #[test]
    fn approval_mode_roundtrips() {
        for mode in [ApprovalMode::Smart, ApprovalMode::Manual, ApprovalMode::Off] {
            assert_eq!(mode.to_string().parse::<ApprovalMode>().unwrap(), mode);
        }
    }

    #[test]
    fn yaml_config_roundtrips_and_preserves_yaml() {
        let root = env::temp_dir().join(format!("exelyn-yaml-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            yaml_config_path(&root),
            "provider: openrouter\nmodel: openrouter/auto\nauto_tts: true\ntts_voice: id-ID-GadisNeural\nmax_proactive_calls_per_day: 4\nsleep_hours: \"22:30-06:00\"\nproactive_interval_seconds: 7\nproactive_debounce_seconds: 3\nproactive_briefing: \"0 8 * * *\"\nproactive_local_check: false\n",
        )
        .unwrap();
        let cfg = Config::load_from(&root).unwrap();
        assert_eq!(cfg.provider, ProviderKind::OpenRouter);
        assert!(cfg.auto_tts);
        assert_eq!(cfg.proactive.max_proactive_calls_per_day, 4);
        assert_eq!(cfg.proactive.sleep_hours, "22:30-06:00");
        assert_eq!(cfg.proactive.proactive_interval_seconds, 7);
        assert_eq!(cfg.proactive.proactive_debounce_seconds, 3);
        assert_eq!(
            cfg.proactive.proactive_briefing.as_deref(),
            Some("0 8 * * *")
        );
        assert!(!cfg.proactive.proactive_local_check);
        cfg.save_to(&root).unwrap();
        assert!(yaml_config_path(&root).exists());
        assert!(!config_path(&root).exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn legacy_model_mapping_is_accepted() {
        let root = env::temp_dir().join(format!("exelyn-legacy-model-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            yaml_config_path(&root),
            "model:\n  provider: openrouter\n  default: openrouter/auto\n  base_url: ''\n  api_mode: chat_completions\n",
        )
        .unwrap();
        let cfg = Config::load_from(&root).unwrap();
        assert_eq!(cfg.model, "openrouter/auto");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn custom_roles_and_mcp_parse_from_yaml() {
        let root = env::temp_dir().join(format!("exelyn-roles-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            yaml_config_path(&root),
            "provider: opencode\nmodel: test/model\nsubagents:\n  roles:\n    auditor:\n      description: Read only\n      tools: [read_file, list_dir]\n      approval: manual\n      max_iterations: 4\n      model: fast/model\nmcp:\n  servers:\n    - name: notes\n      command: python3\n      args: [server.py]\n      read_only: true\n      timeout_secs: 12\n",
        )
        .unwrap();
        let cfg = Config::load_from(&root).unwrap();
        let auditor = &cfg.subagents.roles["auditor"];
        assert!(auditor.allows("read_file"));
        assert!(!auditor.allows("bash"));
        assert_eq!(auditor.approval, Some(ApprovalMode::Manual));
        assert_eq!(auditor.max_iterations, Some(4));
        assert_eq!(auditor.model.as_deref(), Some("fast/model"));
        assert!(cfg.mcp.servers[0].read_only);
        assert_eq!(cfg.mcp.servers.len(), 1);
        assert_eq!(cfg.mcp.servers[0].name, "notes");
        assert!(cfg.mcp.servers[0].read_only);
        assert_eq!(cfg.mcp.servers[0].timeout_secs, 12);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn roles_have_safe_allowlists() {
        let roles = default_roles();
        assert!(roles.contains_key("researcher"));
        assert!(roles.contains_key("coder"));
        assert!(roles["reviewer"].allows("read_file"));
        assert!(!roles["reviewer"].allows("bash"));
        assert!(roles["coder"].allows("write_file"));
        let restricted = RoleConfig {
            tools: vec!["read_file".into()],
            ..Default::default()
        };
        assert!(restricted.allows("read_file"));
        assert!(!restricted.allows("bash"));
        assert!(!restricted.allow_delegate);
    }

    #[test]
    fn legacy_provider_names_still_parse() {
        let legacy = concat!("her", "mes");
        assert_eq!(
            ProviderKind::from_str(legacy).unwrap(),
            ProviderKind::Legacy
        );
        let config: Config = toml::from_str(&format!("provider = \"{legacy}\"\n")).unwrap();
        assert_eq!(config.provider, ProviderKind::Legacy);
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
