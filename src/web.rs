use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Mutex};

use crate::agent::Runtime;
use crate::config::{self, ApprovalMode, Config, ProviderKind};
use crate::cron::CronStore;
use crate::providers::{self, DeviceCode, ProviderClient};
use crate::sessions::SessionStore;
use crate::skills::SkillStore;
use crate::types::AgentEvent;

const INDEX_HTML: &str = include_str!("web/index.html");
const MAX_BODY: usize = 2 * 1024 * 1024;
const MAX_FILE: usize = 512 * 1024;

struct WebState {
    token: Option<String>,
    devices: Mutex<HashMap<String, DeviceCode>>,
    runtimes: Mutex<HashMap<String, Arc<Runtime>>>,
}

pub async fn run(host: &str, port: u16, no_open: bool, token: Option<String>) -> Result<()> {
    let config = Config::load()?;
    let token = token
        .filter(|value| !value.trim().is_empty())
        .or_else(|| (!is_loopback(host)).then(|| uuid::Uuid::new_v4().simple().to_string()));
    let listener = TcpListener::bind((host, port))
        .await
        .with_context(|| format!("bind {host}:{port}"))?;
    let local = listener.local_addr()?;
    let display_host = if host == "0.0.0.0" { "127.0.0.1" } else { host };
    let query = token
        .as_deref()
        .map(|value| format!("?token={value}"))
        .unwrap_or_default();
    let url = format!("http://{display_host}:{}", local.port());
    println!("EXELYN web dashboard: {url}{query}");
    if token.is_some() {
        println!("Token required: {query}");
    }
    if !no_open {
        let _ = webbrowser::open(&format!("{url}{query}"));
    }
    let state = Arc::new(WebState {
        token,
        devices: Mutex::new(HashMap::new()),
        runtimes: Mutex::new(HashMap::new()),
    });
    if !config.provider_ready() {
        eprintln!("warning: provider is not connected yet; use Settings in the dashboard.");
    }
    loop {
        let (stream, peer) = listener.accept().await?;
        let state = state.clone();
        tokio::spawn(async move {
            if let Err(error) = handle(stream, peer, state).await {
                eprintln!("web request {peer}: {error}");
            }
        });
    }
}

fn is_loopback(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

async fn handle(mut stream: TcpStream, _peer: SocketAddr, state: Arc<WebState>) -> Result<()> {
    let request = match read_request(&mut stream).await? {
        Some(request) => request,
        None => return Ok(()),
    };
    if !authorized(&request, &state) {
        return json_response(&mut stream, 401, json!({"error": "unauthorized"})).await;
    }
    let path = request.path.clone();
    let method = request.method.clone();
    match (method.as_str(), path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            text_response(&mut stream, 200, "text/html; charset=utf-8", INDEX_HTML).await
        }
        ("GET", "/api/health") => {
            json_response(
                &mut stream,
                200,
                json!({"ok": true, "app": config::APP_NAME}),
            )
            .await
        }
        ("GET", "/api/state") => json_response(&mut stream, 200, state_json()?).await,
        ("GET", "/api/sessions") => {
            json_response(&mut stream, 200, json!({"sessions": sessions_json()?})).await
        }
        ("POST", "/api/sessions") => {
            let body = body_json(&request);
            let title = body
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("New session");
            let store = SessionStore::new(config::home_root());
            match store.create(title) {
                Ok(session) => json_response(&mut stream, 200, json!(session)).await,
                Err(error) => {
                    json_response(&mut stream, 500, json!({"error": error.to_string()})).await
                }
            }
        }
        ("GET", "/api/skills") => {
            json_response(
                &mut stream,
                200,
                json!({"skills": skills_json(&request.query)?}),
            )
            .await
        }
        ("POST", "/api/skills") => {
            let body = body_json(&request);
            let name = body.get("name").and_then(Value::as_str).unwrap_or("");
            let body_text = body.get("body").and_then(Value::as_str).unwrap_or("");
            if name.trim().is_empty() || body_text.trim().is_empty() {
                return json_response(
                    &mut stream,
                    400,
                    json!({"error": "name and body are required"}),
                )
                .await;
            }
            let store = SkillStore::new(config::home_root());
            match store.install(name, body_text) {
                Ok(path) => {
                    json_response(&mut stream, 200, json!({"ok": true, "path": path})).await
                }
                Err(error) => {
                    json_response(&mut stream, 400, json!({"error": error.to_string()})).await
                }
            }
        }
        ("POST", "/api/skills/delete") => {
            let body = body_json(&request);
            let name = body.get("name").and_then(Value::as_str).unwrap_or("");
            let store = SkillStore::new(config::home_root());
            match store.delete(name) {
                Ok(found) => json_response(&mut stream, 200, json!({"ok": found})).await,
                Err(error) => {
                    json_response(&mut stream, 500, json!({"error": error.to_string()})).await
                }
            }
        }
        ("GET", "/api/tools") => {
            let tools = crate::agent::tool_schema_summary()
                .into_iter()
                .map(|name| json!({"name": name, "source": "native"}))
                .collect::<Vec<_>>();
            json_response(&mut stream, 200, json!({"tools": tools})).await
        }
        ("GET", "/api/toolsets") => {
            let toolsets = crate::tools::TOOLSETS
                .iter()
                .map(|(name, tools)| json!({"name": name, "tools": tools}))
                .collect::<Vec<_>>();
            json_response(&mut stream, 200, json!({"toolsets": toolsets})).await
        }
        ("GET", "/api/portals") => {
            let config = Config::load()?;
            let portals = ProviderKind::ALL
                .into_iter()
                .map(|provider| {
                    let mut probe = config.clone();
                    probe.provider = provider;
                    json!({
                        "id": provider.id(),
                        "label": provider.label(),
                        "base_url": if provider == ProviderKind::Legacy { "configured endpoint" } else { provider.base_url() },
                        "portal_url": provider.portal_url(),
                        "device_flow": provider.uses_device_flow(),
                        "connected": probe.api_key().is_some(),
                    })
                })
                .collect::<Vec<_>>();
            json_response(&mut stream, 200, json!({"portals": portals})).await
        }
        ("GET", "/api/roles") => {
            let config = Config::load()?;
            let roles = config
                .subagents
                .roles
                .iter()
                .map(|(name, role)| {
                    json!({
                        "name": name,
                        "description": role.description,
                        "model": role.model,
                        "tools": role.tools,
                    })
                })
                .collect::<Vec<_>>();
            json_response(&mut stream, 200, json!({"roles": roles})).await
        }
        ("POST", "/api/roles") => {
            let body = body_json(&request);
            let mut config = Config::load()?;
            if let Some(roles) = body.get("roles").and_then(Value::as_object) {
                for (name, value) in roles {
                    if let Some(role) = config.subagents.roles.get_mut(name) {
                        if let Some(model) = value.get("model").and_then(Value::as_str) {
                            role.model = if model.trim().is_empty() {
                                None
                            } else {
                                Some(model.to_string())
                            };
                        }
                    }
                }
            }
            config.save()?;
            json_response(&mut stream, 200, json!({"ok": true})).await
        }
        ("GET", "/api/memory") => {
            let store = crate::memory::MemoryStore::new(config::home_root());
            let query = request.query.get("q").map(String::as_str).unwrap_or("");
            let hits = if query.trim().is_empty() {
                Vec::new()
            } else {
                store.search(query, 30)?
            };
            json_response(
                &mut stream,
                200,
                json!({"stats": store.stats()?, "hits": hits}),
            )
            .await
        }
        ("POST", "/api/memory") => {
            let body = body_json(&request);
            let store = crate::memory::MemoryStore::new(config::home_root());
            let note = body.get("note").and_then(Value::as_str).unwrap_or("");
            if note.trim().is_empty() {
                return json_response(&mut stream, 400, json!({"error": "note is required"})).await;
            }
            if body.get("scope").and_then(Value::as_str) == Some("user") {
                store.add_user(note)?;
            } else {
                store.add(note)?;
            }
            json_response(&mut stream, 200, json!({"ok": true})).await
        }
        ("GET", "/api/kanban") => {
            let store = crate::kanban::KanbanStore::new(config::home_root());
            json_response(&mut stream, 200, json!({"tasks": store.list()?})).await
        }
        ("POST", "/api/kanban") => {
            let body = body_json(&request);
            let store = crate::kanban::KanbanStore::new(config::home_root());
            let action = body.get("action").and_then(Value::as_str).unwrap_or("list");
            let id = body.get("id").and_then(Value::as_str).unwrap_or("");
            let text = body
                .get("text")
                .or_else(|| body.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let task = match action {
                "create" => store.create(
                    text,
                    body.get("description")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    body.get("assignee").and_then(Value::as_str),
                ),
                "claim" => store.claim(
                    id,
                    body.get("assignee")
                        .and_then(Value::as_str)
                        .unwrap_or("operator"),
                ),
                "complete" => store.complete(id),
                "block" => store.block(id, text),
                "unblock" => store.unblock(id),
                "comment" => store.comment(id, "operator", text),
                "heartbeat" => store.heartbeat(id),
                _ => store.show(id),
            };
            match task {
                Ok(task) => {
                    json_response(&mut stream, 200, json!({"ok": true, "task": task})).await
                }
                Err(error) => {
                    json_response(&mut stream, 400, json!({"error": error.to_string()})).await
                }
            }
        }
        ("GET", "/api/cron") => {
            json_response(&mut stream, 200, json!({"jobs": cron_json()?})).await
        }
        ("POST", "/api/cron") => {
            let body = body_json(&request);
            let name = body
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Scheduled task");
            let schedule = body.get("schedule").and_then(Value::as_str).unwrap_or("");
            let prompt = body.get("prompt").and_then(Value::as_str).unwrap_or("");
            let store = CronStore::new(config::home_root());
            match store.add(name, schedule, prompt) {
                Ok(job) => json_response(&mut stream, 200, json!({"ok": true, "job": job})).await,
                Err(error) => {
                    json_response(&mut stream, 400, json!({"error": error.to_string()})).await
                }
            }
        }
        ("POST", "/api/cron/delete") => {
            let body = body_json(&request);
            let id = body.get("id").and_then(Value::as_str).unwrap_or("");
            let store = CronStore::new(config::home_root());
            match store.remove(id) {
                Ok(found) => json_response(&mut stream, 200, json!({"ok": found})).await,
                Err(error) => {
                    json_response(&mut stream, 500, json!({"error": error.to_string()})).await
                }
            }
        }
        ("POST", "/api/cron/toggle") => {
            let body = body_json(&request);
            let id = body.get("id").and_then(Value::as_str).unwrap_or("");
            let enabled = body.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            let store = CronStore::new(config::home_root());
            match store.set_enabled(id, enabled) {
                Ok(found) => {
                    json_response(&mut stream, 200, json!({"ok": found, "enabled": enabled})).await
                }
                Err(error) => {
                    json_response(&mut stream, 500, json!({"error": error.to_string()})).await
                }
            }
        }
        ("GET", "/api/models") => {
            let config = Config::load()?;
            match ProviderClient::new(&config) {
                Ok(client) => match client.list_models().await {
                    Ok(models) => json_response(&mut stream, 200, json!({"models": models})).await,
                    Err(error) => {
                        json_response(&mut stream, 502, json!({"error": error.to_string()})).await
                    }
                },
                Err(error) => {
                    json_response(&mut stream, 400, json!({"error": error.to_string()})).await
                }
            }
        }
        ("POST", "/api/settings") => {
            let body = body_json(&request);
            match save_settings(&body) {
                Ok(cfg) => {
                    json_response(
                        &mut stream,
                        200,
                        json!({"ok": true, "state": state_for(&cfg)}),
                    )
                    .await
                }
                Err(error) => {
                    json_response(&mut stream, 400, json!({"error": error.to_string()})).await
                }
            }
        }
        ("POST", "/api/chat") => {
            let body = body_json(&request);
            let message = body
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if message.is_empty() {
                return json_response(&mut stream, 400, json!({"error": "message is required"}))
                    .await;
            }
            let config = Config::load()?;
            if !config.provider_ready() {
                return json_response(
                    &mut stream,
                    400,
                    json!({"error": "Connect a provider in Settings first."}),
                )
                .await;
            }
            let session_id = body
                .get("session_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            chat_sse(&mut stream, config, session_id, message, state.clone()).await
        }
        ("POST", "/api/approvals") => {
            let body = body_json(&request);
            let session_id = body.get("session_id").and_then(Value::as_str).unwrap_or("");
            let approval_id = body.get("id").and_then(Value::as_str).unwrap_or("");
            let approved = body
                .get("approved")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let runtime = state.runtimes.lock().await.get(session_id).cloned();
            match runtime {
                Some(runtime) => {
                    runtime.approvals.resolve(approval_id, approved).await;
                    json_response(&mut stream, 200, json!({"ok": true, "approved": approved})).await
                }
                None => {
                    json_response(
                        &mut stream,
                        404,
                        json!({"error": "no active runtime for this session"}),
                    )
                    .await
                }
            }
        }
        ("GET", "/api/files") => {
            let path = request.query.get("path").map(String::as_str).unwrap_or(".");
            match list_files(path) {
                Ok(value) => json_response(&mut stream, 200, value).await,
                Err(error) => {
                    json_response(&mut stream, 400, json!({"error": error.to_string()})).await
                }
            }
        }
        ("GET", "/api/file") => {
            let path = request.query.get("path").map(String::as_str).unwrap_or("");
            match read_file(path) {
                Ok(value) => json_response(&mut stream, 200, value).await,
                Err(error) => {
                    json_response(&mut stream, 400, json!({"error": error.to_string()})).await
                }
            }
        }
        ("POST", "/api/terminal") => {
            let body = body_json(&request);
            let command = body.get("command").and_then(Value::as_str).unwrap_or("");
            if command.trim().is_empty() {
                return json_response(&mut stream, 400, json!({"error": "command is required"}))
                    .await;
            }
            let cwd = Config::load()?.workdir();
            let output =
                tokio::time::timeout(Duration::from_secs(30), run_shell(command, &cwd)).await;
            match output {
                Ok(Ok((code, stdout, stderr))) => {
                    json_response(
                        &mut stream,
                        200,
                        json!({"code": code, "stdout": stdout, "stderr": stderr}),
                    )
                    .await
                }
                Ok(Err(error)) => {
                    json_response(&mut stream, 500, json!({"error": error.to_string()})).await
                }
                Err(_) => {
                    json_response(
                        &mut stream,
                        504,
                        json!({"error": "command timed out after 30s"}),
                    )
                    .await
                }
            }
        }
        ("GET", "/api/logs") => json_response(&mut stream, 200, logs_json()?).await,
        ("POST", "/api/portal/device") => {
            let body = body_json(&request);
            let provider = body
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or("exelyn");
            let mut cfg = Config::load()?;
            cfg.provider = provider.parse()?;
            let code = match cfg.provider {
                ProviderKind::Legacy => providers::start_legacy_device(&cfg).await,
                ProviderKind::Exelyn => providers::start_exelyn_device(&cfg).await,
                _ => Err(anyhow::anyhow!(
                    "{} uses an API key, not device flow",
                    cfg.provider.label()
                )),
            };
            match code {
                Ok(code) => {
                    state
                        .devices
                        .lock()
                        .await
                        .insert(code.device_code.clone(), code.clone());
                    json_response(&mut stream, 200, json!({"device_code": code.device_code, "user_code": code.user_code, "verification_uri_complete": code.verification_uri_complete, "expires_in": code.expires_in, "interval": code.interval})).await
                }
                Err(error) => {
                    json_response(&mut stream, 502, json!({"error": error.to_string()})).await
                }
            }
        }
        ("POST", "/api/portal/poll") => {
            let body = body_json(&request);
            let device = body
                .get("device_code")
                .and_then(Value::as_str)
                .unwrap_or("");
            let code = state.devices.lock().await.get(device).cloned();
            let Some(code) = code else {
                return json_response(&mut stream, 400, json!({"error": "unknown device code"}))
                    .await;
            };
            let mut cfg = Config::load()?;
            let provider = body
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or("exelyn");
            cfg.provider = provider.parse()?;
            let token = match cfg.provider {
                ProviderKind::Legacy => providers::poll_legacy_device(&cfg, &code).await,
                ProviderKind::Exelyn => providers::poll_exelyn_device(&cfg, &code).await,
                _ => Err(anyhow::anyhow!("provider does not use device flow")),
            };
            match token {
                Ok(token) => {
                    cfg.store_token(&token)?;
                    state.devices.lock().await.remove(device);
                    json_response(&mut stream, 200, json!({"ok": true, "connected": true})).await
                }
                Err(error) => {
                    json_response(
                        &mut stream,
                        202,
                        json!({"ok": false, "pending": true, "message": error.to_string()}),
                    )
                    .await
                }
            }
        }
        ("GET", path) if path.starts_with("/api/sessions/") => {
            let id = path.trim_start_matches("/api/sessions/");
            let store = SessionStore::new(config::home_root());
            match store.load(id) {
                Ok(Some(session)) => json_response(&mut stream, 200, json!(session)).await,
                Ok(None) => {
                    json_response(&mut stream, 404, json!({"error": "session not found"})).await
                }
                Err(error) => {
                    json_response(&mut stream, 500, json!({"error": error.to_string()})).await
                }
            }
        }
        _ => json_response(&mut stream, 404, json!({"error": "not found"})).await,
    }
}

fn authorized(request: &Request, state: &WebState) -> bool {
    let Some(expected) = &state.token else {
        return true;
    };
    if request.query.get("token") == Some(expected) {
        return true;
    }
    request
        .headers
        .get("authorization")
        .is_some_and(|value| value == &format!("Bearer {expected}"))
}

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

async fn read_request(stream: &mut TcpStream) -> Result<Option<Request>> {
    let mut data = Vec::new();
    let mut buffer = [0u8; 8192];
    let header_end = loop {
        let read = stream.read(&mut buffer).await?;
        if read == 0 {
            return Ok(None);
        }
        data.extend_from_slice(&buffer[..read]);
        if let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n") {
            break position + 4;
        }
        if data.len() > MAX_BODY {
            anyhow::bail!("request headers too large");
        }
    };
    let head = String::from_utf8_lossy(&data[..header_end]);
    let mut lines = head.lines();
    let request_line = lines.next().context("missing request line")?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/");
    let (path, query) = split_target(target);
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            headers.insert(key.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0)
        .min(MAX_BODY);
    while data.len() < header_end + length {
        let read = stream.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..read]);
    }
    let body = data[header_end..data.len().min(header_end + length)].to_vec();
    Ok(Some(Request {
        method,
        path,
        query,
        headers,
        body,
    }))
}

fn split_target(target: &str) -> (String, HashMap<String, String>) {
    let (path, raw_query) = target.split_once('?').unwrap_or((target, ""));
    let mut query = HashMap::new();
    for pair in raw_query.split('&').filter(|value| !value.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        query.insert(
            urlencoding::decode(key).unwrap_or_default().into_owned(),
            urlencoding::decode(value).unwrap_or_default().into_owned(),
        );
    }
    (path.to_string(), query)
}

fn body_json(request: &Request) -> Value {
    serde_json::from_slice(&request.body).unwrap_or_else(|_| json!({}))
}

async fn json_response(stream: &mut TcpStream, status: u16, body: Value) -> Result<()> {
    let body = serde_json::to_vec(&body)?;
    write_response(stream, status, "application/json; charset=utf-8", &body).await
}

async fn text_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &str,
) -> Result<()> {
    write_response(stream, status, content_type, body.as_bytes()).await
}

async fn write_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> Result<()> {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        504 => "Gateway Timeout",
        _ => "Response",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.shutdown().await?;
    Ok(())
}

async fn sse_chunk(stream: &mut TcpStream, value: Value) -> Result<()> {
    let payload = format!("data: {}\n\n", serde_json::to_string(&value)?);
    let chunk = format!("{:x}\r\n{payload}\r\n", payload.len());
    stream.write_all(chunk.as_bytes()).await?;
    Ok(())
}

async fn chat_sse(
    stream: &mut TcpStream,
    config: Config,
    session_id: String,
    message: String,
    state: Arc<WebState>,
) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let runtime = Runtime::new(config, tx)?;
    let session = if session_id.trim().is_empty() {
        runtime
            .sessions
            .create(message.chars().take(48).collect::<String>())?
    } else {
        runtime.sessions.load(&session_id)?.unwrap_or_else(|| {
            runtime
                .sessions
                .create(message.chars().take(48).collect::<String>())
                .unwrap()
        })
    };
    let sid = session.id.clone();
    state
        .runtimes
        .lock()
        .await
        .insert(sid.clone(), runtime.clone());
    let task_runtime = runtime.clone();
    let task_message = message.clone();
    let mut task =
        tokio::spawn(async move { task_runtime.run_turn(&sid, &task_message, "main").await });
    stream
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n",
        )
        .await?;
    sse_chunk(
        stream,
        json!({"type": "meta", "session_id": session.id, "title": session.title}),
    )
    .await?;
    loop {
        tokio::select! {
            event = rx.recv() => {
                let Some(event) = event else { break; };
                let value = event_json(event);
                sse_chunk(stream, value).await?;
            }
            outcome = &mut task => {
                match outcome {
                    Ok(Ok(answer)) => sse_chunk(stream, json!({"type": "done", "text": answer})).await?,
                    Ok(Err(error)) => sse_chunk(stream, json!({"type": "error", "message": error.to_string()})).await?,
                    Err(error) => sse_chunk(stream, json!({"type": "error", "message": error.to_string()})).await?,
                }
                break;
            }
        }
    }
    stream.write_all(b"0\r\n\r\n").await?;
    stream.shutdown().await?;
    Ok(())
}

fn event_json(event: AgentEvent) -> Value {
    match event {
        AgentEvent::TextDelta { agent, text } => {
            json!({"type": "delta", "agent": agent, "text": text})
        }
        AgentEvent::ToolStart {
            agent,
            id,
            name,
            args,
        } => json!({"type": "tool_start", "agent": agent, "id": id, "name": name, "args": args}),
        AgentEvent::ToolResult { id, ok, output } => {
            json!({"type": "tool_result", "id": id, "ok": ok, "output": output})
        }
        AgentEvent::ApprovalRequest {
            agent,
            id,
            tool,
            command,
            reason,
        } => {
            json!({"type": "approval", "agent": agent, "id": id, "tool": tool, "command": command, "reason": reason})
        }
        AgentEvent::ApprovalResolved { approved } => {
            json!({"type": "approval_resolved", "approved": approved})
        }
        AgentEvent::AgentSpawned { agent, role } => {
            json!({"type": "agent_spawned", "agent": agent, "role": role, "state": "thinking"})
        }
        AgentEvent::AgentStatus {
            agent,
            state,
            detail,
        } => json!({"type": "agent_status", "agent": agent, "state": state, "detail": detail}),
        AgentEvent::AgentDone { agent, summary } => {
            json!({"type": "agent_done", "agent": agent, "summary": summary})
        }
        AgentEvent::TurnDone { agent } => json!({"type": "turn_done", "agent": agent}),
        AgentEvent::Notice(text) => json!({"type": "notice", "text": text}),
        AgentEvent::ProactiveReport { text, .. } => json!({"type": "notice", "text": text}),
        AgentEvent::Reminder { text, .. } => json!({"type": "notice", "text": text}),
        AgentEvent::Error(message) => json!({"type": "error", "message": message}),
    }
}

fn state_json() -> Result<Value> {
    let config = Config::load()?;
    Ok(state_for(&config))
}

fn state_for(config: &Config) -> Value {
    json!({
        "app": config::APP_NAME,
        "provider": config.provider.id(),
        "provider_label": config.provider.label(),
        "model": config.model,
        "approval": config.approval_mode.to_string(),
        "cwd": config.workdir(),
        "home": config::home_root(),
        "connected": config.provider_ready(),
        "providers": ProviderKind::ALL.iter().map(|provider| json!({
            "id": provider.id(),
            "label": provider.label(),
            "portal": provider.portal_url(),
            "base_url": if *provider == ProviderKind::Legacy { "configured endpoint" } else { provider.base_url() },
            "device_flow": provider.uses_device_flow(),
            "connected": *provider == config.provider && config.provider_ready(),
        })).collect::<Vec<_>>(),
        "sessions": sessions_json().unwrap_or_default(),
        "skills": skills_json(&HashMap::new()).unwrap_or_default(),
        "cron": cron_json().unwrap_or_default(),
        "cats": cat_state(),
    })
}

fn sessions_json() -> Result<Vec<Value>> {
    let store = SessionStore::new(config::home_root());
    Ok(store
        .list()?
        .into_iter()
        .map(|session| {
            json!({
                "id": session.id,
                "title": session.title,
                "messages": session.messages,
                "updated_at": session.updated_at,
            })
        })
        .collect())
}

fn skills_json(query: &HashMap<String, String>) -> Result<Vec<Value>> {
    let store = SkillStore::new(config::home_root());
    let skills = match query.get("q").filter(|value| !value.trim().is_empty()) {
        Some(query) => store.search(query, 50)?,
        None => store.list()?,
    };
    Ok(skills
        .into_iter()
        .map(|skill| {
            json!({
                "name": skill.name,
                "description": skill.description,
                "slug": skill.slug,
                "version": skill.version,
                "tags": skill.tags,
                "uses": skill.uses,
                "assets": skill.assets,
            })
        })
        .collect())
}

fn cron_json() -> Result<Vec<Value>> {
    let store = CronStore::new(config::home_root());
    Ok(store
        .list()?
        .into_iter()
        .map(|job| {
            json!({
                "id": job.id,
                "name": job.name,
                "schedule": job.schedule,
                "prompt": job.prompt,
                "enabled": job.enabled,
                "last_run": job.last_run,
            })
        })
        .collect())
}

fn cat_state() -> Vec<Value> {
    [
        ("lead", "lead", "#E5E7EB"),
        ("architect", "architect", "#22D3EE"),
        ("frontend", "frontend", "#A78BFA"),
        ("backend", "backend", "#34D399"),
        ("researcher", "researcher", "#38BDF8"),
        ("qa", "qa", "#FBBF24"),
    ]
    .into_iter()
    .map(|(role, label, color)| json!({"role": role, "label": label, "color": color, "state": "idle"}))
    .collect()
}

fn save_settings(body: &Value) -> Result<Config> {
    let mut config = Config::load()?;
    let previous_provider = config.provider;
    if let Some(provider) = body.get("provider").and_then(Value::as_str) {
        if !provider.trim().is_empty() {
            config.provider = provider.parse()?;
        }
    }
    if config.provider != previous_provider {
        config.api_key.clear();
        config.model.clear();
    }
    if let Some(model) = body.get("model").and_then(Value::as_str) {
        if !model.trim().is_empty() {
            config.model = model.trim().to_string();
        }
    }
    if let Some(key) = body.get("api_key").and_then(Value::as_str) {
        if !key.trim().is_empty() {
            config.store_token(key.trim())?;
            config.api_key.clear();
        }
    }
    if let Some(approval) = body.get("approval").and_then(Value::as_str) {
        config.approval_mode = approval.parse::<ApprovalMode>()?;
    }
    config.save()?;
    Ok(config)
}

fn list_files(path: &str) -> Result<Value> {
    let root = config::home_root();
    let cwd = Config::load()?.workdir();
    let path = PathBuf::from(path);
    let path = if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    };
    let canonical = path.canonicalize().unwrap_or(path);
    if !canonical.starts_with(&cwd) && !canonical.starts_with(&root) {
        anyhow::bail!("path is outside the workspace and EXELYN home");
    }
    let mut entries = Vec::new();
    for entry in
        std::fs::read_dir(&canonical).with_context(|| format!("read {}", canonical.display()))?
    {
        let entry = entry?;
        let metadata = entry.metadata()?;
        entries.push(json!({
            "name": entry.file_name().to_string_lossy(),
            "path": entry.path(),
            "dir": metadata.is_dir(),
            "bytes": metadata.len(),
        }));
        if entries.len() >= 500 {
            break;
        }
    }
    entries.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({"path": canonical, "entries": entries}))
}

fn read_file(path: &str) -> Result<Value> {
    if path.trim().is_empty() {
        anyhow::bail!("path is required");
    }
    let root = config::home_root();
    let cwd = Config::load()?.workdir();
    let path = PathBuf::from(path);
    let path = if path.is_absolute() {
        path
    } else {
        cwd.join(path)
    };
    let canonical = path.canonicalize().unwrap_or(path);
    if !canonical.starts_with(&cwd) && !canonical.starts_with(&root) {
        anyhow::bail!("path is outside the workspace and EXELYN home");
    }
    let metadata = std::fs::metadata(&canonical)?;
    if metadata.len() as usize > MAX_FILE {
        anyhow::bail!("file is larger than 512 KiB");
    }
    let content = std::fs::read_to_string(&canonical).unwrap_or_else(|_| "<binary file>".into());
    Ok(json!({"path": canonical, "content": content, "bytes": metadata.len()}))
}

async fn run_shell(command: &str, cwd: &PathBuf) -> Result<(i32, String, String)> {
    let output = tokio::process::Command::new("sh")
        .arg("-lc")
        .arg(command)
        .current_dir(cwd)
        .kill_on_drop(true)
        .output()
        .await?;
    Ok((
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout)
            .chars()
            .take(200_000)
            .collect(),
        String::from_utf8_lossy(&output.stderr)
            .chars()
            .take(100_000)
            .collect(),
    ))
}

fn logs_json() -> Result<Value> {
    let root = config::home_root().join("logs");
    let mut files = Vec::new();
    if root.is_dir() {
        for entry in std::fs::read_dir(&root)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                files.push(json!({
                    "name": entry.file_name().to_string_lossy(),
                    "bytes": entry.metadata()?.len(),
                    "path": entry.path(),
                }));
            }
        }
    }
    files.sort_by(|a, b| b["name"].as_str().cmp(&a["name"].as_str()));
    Ok(json!({"logs": files, "dir": root}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_query_is_decoded() {
        let (path, query) = split_target("/api/file?path=%2Ftmp%2Fa.txt&x=1");
        assert_eq!(path, "/api/file");
        assert_eq!(query.get("path").map(String::as_str), Some("/tmp/a.txt"));
        assert_eq!(query.get("x").map(String::as_str), Some("1"));
    }

    #[test]
    fn cat_state_has_six_roles() {
        let cats = cat_state();
        assert_eq!(cats.len(), 6);
        assert!(cats.iter().any(|cat| cat["role"] == "lead"));
        assert!(cats.iter().any(|cat| cat["role"] == "qa"));
    }

    #[test]
    fn event_json_maps_text_deltas() {
        let value = event_json(AgentEvent::TextDelta {
            agent: "main".into(),
            text: "hello".into(),
        });
        assert_eq!(value["type"], "delta");
        assert_eq!(value["text"], "hello");
    }
}
