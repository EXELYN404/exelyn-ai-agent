use std::collections::BTreeMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, OnceCell, RwLock};
use tokio::time::timeout;

use crate::config::{McpConfig, McpServerConfig};
use crate::types::ToolOutcome;

const PROTOCOL_VERSION: &str = "2024-11-05";
const MAX_MCP_OUTPUT: usize = 32_000;
const MCP_PREFIX: &str = "mcp__";

#[derive(Clone, Debug)]
pub struct McpTool {
    pub exposed: String,
    pub server: String,
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub read_only: bool,
}

#[derive(Clone, Debug)]
pub struct McpServerStatus {
    pub name: String,
    pub ok: bool,
    pub tools: usize,
    pub error: Option<String>,
}

struct RunningServer {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: AtomicU64,
    timeout: Duration,
}

impl RunningServer {
    async fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let mut line = serde_json::to_string(&payload)?;
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.flush().await?;
        self.read_response(id).await
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<()> {
        let payload = json!({"jsonrpc": "2.0", "method": method, "params": params});
        let mut line = serde_json::to_string(&payload)?;
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await?;
        self.stdin.flush().await?;
        Ok(())
    }

    async fn read_response(&mut self, id: u64) -> Result<Value> {
        let deadline = tokio::time::Instant::now() + self.timeout;
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Err(anyhow!("MCP response timed out"));
            }
            let mut line = String::new();
            let read = timeout(remaining, self.stdout.read_line(&mut line)).await;
            let read = match read {
                Ok(read) => read?,
                Err(_) => return Err(anyhow!("MCP response timed out")),
            };
            if read == 0 {
                return Err(anyhow!("MCP server closed stdout"));
            }
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let value: Value = serde_json::from_str(line).with_context(|| {
                format!(
                    "invalid MCP JSON: {}",
                    line.chars().take(200).collect::<String>()
                )
            })?;
            let matches = value
                .get("id")
                .map(|value| {
                    value.as_u64() == Some(id)
                        || value
                            .as_str()
                            .map(|text| text == id.to_string())
                            .unwrap_or(false)
                })
                .unwrap_or(false);
            if matches {
                if let Some(error) = value.get("error") {
                    return Err(anyhow!("MCP error: {error}"));
                }
                return Ok(value.get("result").cloned().unwrap_or(Value::Null));
            }
            if value.get("method").is_some() {
                // Server-initiated notifications are not needed by this client.
                continue;
            }
        }
    }
}

struct McpInner {
    config: McpConfig,
    ready: OnceCell<()>,
    tools: RwLock<Vec<McpTool>>,
    servers: RwLock<BTreeMap<String, Arc<Mutex<RunningServer>>>>,
    status: RwLock<Vec<McpServerStatus>>,
}

#[derive(Clone)]
pub struct McpManager {
    inner: Arc<McpInner>,
}

impl Default for McpManager {
    fn default() -> Self {
        Self::new(McpConfig::default())
    }
}

impl McpManager {
    pub fn new(config: McpConfig) -> Self {
        Self {
            inner: Arc::new(McpInner {
                config,
                ready: OnceCell::new(),
                tools: RwLock::new(Vec::new()),
                servers: RwLock::new(BTreeMap::new()),
                status: RwLock::new(Vec::new()),
            }),
        }
    }

    pub async fn ensure_ready(&self) {
        self.inner
            .ready
            .get_or_init(|| async { self.connect_all().await })
            .await;
    }

    pub async fn tools(&self) -> Vec<McpTool> {
        self.inner.tools.read().await.clone()
    }

    pub async fn definitions(&self) -> Vec<Value> {
        self.tools()
            .await
            .into_iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "function": {
                        "name": tool.exposed,
                        "description": format!("MCP [{}]: {}", tool.server, tool.description),
                        "parameters": tool.input_schema,
                    }
                })
            })
            .collect()
    }

    pub async fn is_read_only(&self, exposed: &str) -> bool {
        self.inner
            .tools
            .read()
            .await
            .iter()
            .find(|tool| tool.exposed == exposed)
            .map(|tool| tool.read_only)
            .unwrap_or(false)
    }

    pub async fn status(&self) -> Vec<McpServerStatus> {
        self.inner.status.read().await.clone()
    }

    pub async fn call(&self, exposed: &str, arguments: Value) -> Result<ToolOutcome> {
        self.ensure_ready().await;
        let tool = self
            .inner
            .tools
            .read()
            .await
            .iter()
            .find(|tool| tool.exposed == exposed)
            .cloned()
            .ok_or_else(|| anyhow!("unknown MCP tool {exposed}"))?;
        let server = self
            .inner
            .servers
            .read()
            .await
            .get(&tool.server)
            .cloned()
            .ok_or_else(|| anyhow!("MCP server {} is not running", tool.server))?;
        let mut server = server.lock().await;
        let result = server
            .request(
                "tools/call",
                json!({"name": tool.name, "arguments": arguments}),
            )
            .await?;
        let is_error = result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut text = String::new();
        if let Some(content) = result.get("content").and_then(Value::as_array) {
            for item in content {
                if let Some(value) = item.get("text").and_then(Value::as_str) {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(value);
                } else {
                    text.push_str(&serde_json::to_string(item).unwrap_or_default());
                }
            }
        }
        if text.is_empty() {
            text = serde_json::to_string(&result).unwrap_or_default();
        }
        if text.chars().count() > MAX_MCP_OUTPUT {
            text = text.chars().take(MAX_MCP_OUTPUT).collect::<String>();
            text.push_str("\n...[MCP output truncated]");
        }
        let display = format!(
            "mcp · {}/{} · {}",
            tool.server,
            tool.name,
            if is_error { "error" } else { "ok" }
        );
        Ok(if is_error {
            ToolOutcome::err(text, display)
        } else {
            ToolOutcome::ok(text, display)
        })
    }

    async fn connect_all(&self) {
        for config in self.inner.config.servers.clone() {
            if !config.enabled || config.name.trim().is_empty() || config.command.trim().is_empty()
            {
                continue;
            }
            match timeout(
                Duration::from_secs(config.timeout_secs.max(1)),
                connect_server(&config),
            )
            .await
            {
                Ok(Ok((server, tools))) => {
                    let count = tools.len();
                    self.inner
                        .servers
                        .write()
                        .await
                        .insert(config.name.clone(), Arc::new(Mutex::new(server)));
                    self.inner.tools.write().await.extend(tools);
                    self.inner.status.write().await.push(McpServerStatus {
                        name: config.name,
                        ok: true,
                        tools: count,
                        error: None,
                    });
                }
                Ok(Err(error)) => {
                    self.inner.status.write().await.push(McpServerStatus {
                        name: config.name,
                        ok: false,
                        tools: 0,
                        error: Some(error.to_string()),
                    });
                }
                Err(_) => {
                    self.inner.status.write().await.push(McpServerStatus {
                        name: config.name,
                        ok: false,
                        tools: 0,
                        error: Some("connection timed out".into()),
                    });
                }
            }
        }
    }
}

async fn connect_server(config: &McpServerConfig) -> Result<(RunningServer, Vec<McpTool>)> {
    let mut command = Command::new(&config.command);
    command
        .args(&config.args)
        .envs(&config.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .with_context(|| format!("spawn MCP server {}", config.name))?;
    let stdin = child.stdin.take().context("MCP server stdin")?;
    let stdout = child.stdout.take().context("MCP server stdout")?;
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
                line.clear();
            }
        });
    }
    let mut server = RunningServer {
        child,
        stdin,
        stdout: BufReader::new(stdout),
        next_id: AtomicU64::new(1),
        timeout: Duration::from_secs(config.timeout_secs.max(1)),
    };
    let init = server
        .request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": {"name": "exelyn-agent", "version": env!("CARGO_PKG_VERSION")}
            }),
        )
        .await
        .with_context(|| format!("initialize MCP server {}", config.name))?;
    if init.get("protocolVersion").is_none() && init.get("serverInfo").is_none() {
        return Err(anyhow!("MCP initialize returned no server info"));
    }
    server
        .notify("notifications/initialized", json!({}))
        .await?;

    let mut tools = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..20 {
        let params = cursor
            .as_ref()
            .map(|cursor| json!({"cursor": cursor}))
            .unwrap_or_else(|| json!({}));
        let result = server.request("tools/list", params).await?;
        if let Some(list) = result.get("tools").and_then(Value::as_array) {
            for tool in list {
                let Some(name) = tool.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let description = tool
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let input_schema = tool
                    .get("inputSchema")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
                let read_only = config.read_only
                    || tool
                        .get("annotations")
                        .and_then(|value| value.get("readOnlyHint"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                tools.push(McpTool {
                    exposed: exposed_name(&config.name, name),
                    server: config.name.clone(),
                    name: name.to_string(),
                    description,
                    input_schema,
                    read_only,
                });
            }
        }
        cursor = result
            .get("nextCursor")
            .and_then(Value::as_str)
            .filter(|cursor| !cursor.is_empty())
            .map(str::to_string);
        if cursor.is_none() {
            break;
        }
    }
    if tools.is_empty() {
        // Keep the process alive even if the server exposes no tools; it may
        // publish resources or prompts later.
    }
    Ok((server, tools))
}

pub fn exposed_name(server: &str, tool: &str) -> String {
    format!(
        "{MCP_PREFIX}{}__{}",
        sanitize_component(server),
        sanitize_component(tool)
    )
}

fn sanitize_component(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn names_are_namespaced_and_safe() {
        assert_eq!(
            exposed_name("my server", "read/file"),
            "mcp__my_server__read_file"
        );
    }

    #[tokio::test]
    async fn stdio_server_discovers_and_calls_a_tool() {
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!("exelyn-mcp-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let script = root.join("server.py");
        let mut file = std::fs::File::create(&script).unwrap();
        file.write_all(r#"
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    method = message.get("method")
    ident = message.get("id")
    if method == "initialize":
        result = {"protocolVersion": "2024-11-05", "capabilities": {"tools": {}}, "serverInfo": {"name": "mock", "version": "1"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "echo", "description": "Echo text", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}, "annotations": {"readOnlyHint": True}}]}
    elif method == "tools/call":
        text = message.get("params", {}).get("arguments", {}).get("text", "")
        result = {"content": [{"type": "text", "text": "echo: " + text}], "isError": False}
    else:
        continue
    print(json.dumps({"jsonrpc": "2.0", "id": ident, "result": result}), flush=True)
"#.as_bytes()).unwrap();
        let manager = McpManager::new(McpConfig {
            servers: vec![McpServerConfig {
                name: "mock".into(),
                command: "python3".into(),
                args: vec![script.display().to_string()],
                ..Default::default()
            }],
        });
        manager.ensure_ready().await;
        let tools = manager.tools().await;
        assert_eq!(tools.len(), 1, "{:?}", manager.status().await);
        assert_eq!(tools[0].exposed, "mcp__mock__echo");
        assert!(tools[0].read_only);
        let result = manager
            .call("mcp__mock__echo", json!({"text": "hello"}))
            .await
            .unwrap();
        assert!(result.ok);
        assert_eq!(result.content, "echo: hello");
        let _ = std::fs::remove_dir_all(root);
    }
}
