use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use futures_util::StreamExt;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, USER_AGENT};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::config::{Config, ProviderKind};
use crate::types::{AgentEvent, Message, ToolCall, ToolFunction};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub free: bool,
}

#[derive(Clone, Debug)]
pub struct AssistantTurn {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
}

#[derive(Clone)]
pub struct ProviderClient {
    pub kind: ProviderKind,
    pub model: String,
    api_key: String,
    base_url: String,
    http: reqwest::Client,
}

#[derive(Debug, Clone)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri_complete: String,
    pub expires_in: u64,
    pub interval: u64,
}

impl ProviderClient {
    pub fn new(cfg: &Config) -> Result<Self> {
        let api_key = cfg.api_key().ok_or_else(|| {
            anyhow!(
                "{} is not connected; run `exelyn setup` or `exelyn portal`",
                cfg.provider.label()
            )
        })?;
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(600))
            .build()?;
        let base_url = std::env::var("EXELYN_BASE_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| cfg.provider.base_url().to_string());
        Ok(Self {
            kind: cfg.provider,
            model: cfg.model.clone(),
            api_key,
            base_url: base_url.trim_end_matches('/').to_string(),
            http,
        })
    }

    pub async fn list_models(&self) -> Result<Vec<ModelInfo>> {
        let url = format!("{}/models", self.base_url);
        let resp = self
            .http
            .get(&url)
            .header(AUTHORIZATION, format!("Bearer {}", self.api_key))
            .header(USER_AGENT, "exelyn-agent/0.1")
            .send()
            .await
            .with_context(|| format!("GET {url}"))?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            anyhow::bail!(
                "{} models endpoint returned {}: {}",
                self.kind.label(),
                status,
                truncate(&body, 400)
            );
        }
        parse_models(&body)
    }

    pub async fn stream_chat(
        &self,
        messages: &[Message],
        tools: &[Value],
        events: &mpsc::UnboundedSender<AgentEvent>,
        agent: &str,
    ) -> Result<AssistantTurn> {
        let mut model = self.model.clone();
        let mut tried_free = false;
        let resp = loop {
            let mut payload = json!({
                "model": model,
                "messages": messages,
                "stream": true,
            });
            if !tools.is_empty() {
                payload["tools"] = Value::Array(tools.to_vec());
                payload["tool_choice"] = json!("auto");
            }

            let mut request = self
                .http
                .post(format!("{}/chat/completions", self.base_url))
                .header(AUTHORIZATION, format!("Bearer {}", self.api_key))
                .header(CONTENT_TYPE, "application/json")
                .header(USER_AGENT, "exelyn-agent/0.1")
                .json(&payload);
            if self.kind == ProviderKind::OpenRouter {
                request = request
                    .header(
                        "HTTP-Referer",
                        "https://github.com/EXELYN404/exelyn-ai-agent",
                    )
                    .header("X-Title", "EXELYN AGENT");
            }

            let resp = request.send().await.context("POST chat/completions")?;
            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                if status.as_u16() == 402
                    && self.kind == ProviderKind::Kilo
                    && !tried_free
                    && model != "kilo-auto/free"
                {
                    let _ = events.send(AgentEvent::Notice(
                        "Kilo Code model needs credits; retrying with kilo-auto/free.".into(),
                    ));
                    model = "kilo-auto/free".into();
                    tried_free = true;
                    continue;
                }
                anyhow::bail!(
                    "{} chat endpoint returned {}: {}",
                    self.kind.label(),
                    status,
                    truncate(&body, 600)
                );
            }
            break resp;
        };

        let content_type = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        if !content_type.contains("event-stream") {
            let value: Value = resp
                .json()
                .await
                .context("parse non-streaming chat response")?;
            return parse_full_message(&value, events, agent);
        }

        let mut stream = resp.bytes_stream();
        let mut buffer = String::new();
        let mut data_lines: Vec<String> = Vec::new();
        let mut content = String::new();
        let mut calls: BTreeMap<usize, PartialCall> = BTreeMap::new();
        let mut saw_event = false;

        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("read chat stream")?;
            buffer.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(newline) = buffer.find('\n') {
                let mut line = buffer[..newline].to_string();
                buffer.drain(..=newline);
                if line.ends_with('\r') {
                    line.pop();
                }
                if line.is_empty() {
                    if !data_lines.is_empty() {
                        let data = data_lines.join("\n");
                        data_lines.clear();
                        if data.trim() == "[DONE]" {
                            return finish_turn(content, calls, events, agent);
                        }
                        saw_event = true;
                        if let Ok(value) = serde_json::from_str::<Value>(&data) {
                            consume_stream_value(&value, &mut content, &mut calls, events, agent)?;
                        }
                    }
                    continue;
                }
                if let Some(rest) = line.strip_prefix("data:") {
                    data_lines.push(rest.trim_start().to_string());
                }
            }
        }
        if !data_lines.is_empty() {
            let data = data_lines.join("\n");
            if data.trim() != "[DONE]" {
                if let Ok(value) = serde_json::from_str::<Value>(&data) {
                    consume_stream_value(&value, &mut content, &mut calls, events, agent)?;
                }
            }
        }
        if !saw_event && content.is_empty() && calls.is_empty() {
            anyhow::bail!("{} returned an empty stream", self.kind.label());
        }
        finish_turn(content, calls, events, agent)
    }
}

#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

fn finish_turn(
    content: String,
    calls: BTreeMap<usize, PartialCall>,
    events: &mpsc::UnboundedSender<AgentEvent>,
    agent: &str,
) -> Result<AssistantTurn> {
    if content.is_empty() && calls.is_empty() {
        let _ = events.send(AgentEvent::Notice(format!(
            "{agent}: model returned an empty reply"
        )));
    }
    let tool_calls = calls
        .into_values()
        .enumerate()
        .filter(|(_, call)| !call.name.trim().is_empty())
        .map(|(index, call)| ToolCall {
            id: if call.id.trim().is_empty() {
                format!("call_{index}")
            } else {
                call.id
            },
            kind: "function".into(),
            function: ToolFunction {
                name: call.name,
                arguments: if call.arguments.trim().is_empty() {
                    "{}".into()
                } else {
                    call.arguments
                },
            },
        })
        .collect();
    Ok(AssistantTurn {
        content,
        tool_calls,
    })
}

fn consume_stream_value(
    value: &Value,
    content: &mut String,
    calls: &mut BTreeMap<usize, PartialCall>,
    events: &mpsc::UnboundedSender<AgentEvent>,
    agent: &str,
) -> Result<()> {
    if let Some(error) = value.get("error") {
        anyhow::bail!(
            "provider stream error: {}",
            truncate(&error.to_string(), 400)
        );
    }
    let Some(choice) = value.get("choices").and_then(|c| c.get(0)) else {
        return Ok(());
    };
    if let Some(delta) = choice.get("delta") {
        if let Some(text) = delta.get("content").and_then(Value::as_str) {
            if !text.is_empty() {
                content.push_str(text);
                let _ = events.send(AgentEvent::TextDelta {
                    agent: agent.to_string(),
                    text: text.to_string(),
                });
            }
        }
        if let Some(items) = delta.get("tool_calls").and_then(Value::as_array) {
            for item in items {
                let index = item.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let entry = calls.entry(index).or_default();
                if let Some(id) = item.get("id").and_then(Value::as_str) {
                    entry.id.push_str(id);
                }
                if let Some(function) = item.get("function") {
                    if let Some(name) = function.get("name").and_then(Value::as_str) {
                        entry.name.push_str(name);
                    }
                    if let Some(args) = function.get("arguments").and_then(Value::as_str) {
                        entry.arguments.push_str(args);
                    }
                }
            }
        }
    }
    Ok(())
}

fn parse_full_message(
    value: &Value,
    events: &mpsc::UnboundedSender<AgentEvent>,
    agent: &str,
) -> Result<AssistantTurn> {
    if let Some(error) = value.get("error") {
        anyhow::bail!("provider error: {}", truncate(&error.to_string(), 500));
    }
    let message = value
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .ok_or_else(|| anyhow!("provider response has no choices[0].message"))?;
    let content = message
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if !content.is_empty() {
        let _ = events.send(AgentEvent::TextDelta {
            agent: agent.to_string(),
            text: content.clone(),
        });
    }
    let tool_calls = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let function = item.get("function")?;
                    let name = function.get("name")?.as_str()?.to_string();
                    if name.is_empty() {
                        return None;
                    }
                    Some(ToolCall {
                        id: item
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("call")
                            .to_string(),
                        kind: "function".into(),
                        function: ToolFunction {
                            name,
                            arguments: function
                                .get("arguments")
                                .map(|v| {
                                    v.as_str()
                                        .map(str::to_string)
                                        .unwrap_or_else(|| v.to_string())
                                })
                                .unwrap_or_else(|| "{}".into()),
                        },
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(AssistantTurn {
        content,
        tool_calls,
    })
}

fn parse_models(body: &str) -> Result<Vec<ModelInfo>> {
    let value: Value = serde_json::from_str(body).context("parse models response")?;
    let items = value
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| value.as_array())
        .ok_or_else(|| anyhow!("models response has no data array"))?;
    let mut models = Vec::new();
    for item in items {
        if let Some(id) = item.get("id").and_then(Value::as_str) {
            if id.trim().is_empty() {
                continue;
            }
            let name = item
                .get("name")
                .or_else(|| item.get("display_name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let free = item
                .get("isFree")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| id.ends_with(":free") || id == "kilo-auto/free");
            models.push(ModelInfo {
                id: id.to_string(),
                name,
                free,
            });
        }
    }
    models.sort_by(|a, b| b.free.cmp(&a.free).then(a.id.cmp(&b.id)));
    models.dedup_by(|a, b| a.id == b.id);
    Ok(models)
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}

fn exelyn_origin(cfg: &Config) -> String {
    cfg.provider.portal_url().trim_end_matches('/').to_string()
}

pub async fn start_exelyn_device(cfg: &Config) -> Result<DeviceCode> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let url = format!("{}/api/auth/device/code", exelyn_origin(cfg));
    let resp = http
        .post(&url)
        .json(&json!({"client_name": "EXELYN AGENT", "scope": "inference:invoke"}))
        .send()
        .await
        .with_context(|| format!("POST {url}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!(
            "EXELYN device-code endpoint returned {}: {}",
            status,
            truncate(&body, 400)
        );
    }
    let value: Value = serde_json::from_str(&body).context("parse device-code response")?;
    let device_code = text_field(&value, &["device_code", "deviceCode"]);
    let user_code = text_field(&value, &["user_code", "userCode", "code"]);
    let verification_uri = text_field(
        &value,
        &["verification_uri", "verification_url", "verificationUri"],
    );
    let complete = text_field(
        &value,
        &["verification_uri_complete", "verification_url_complete"],
    );
    if device_code.is_empty() || user_code.is_empty() {
        anyhow::bail!("EXELYN device-code response did not include a device code");
    }
    let verification_uri = if verification_uri.is_empty() {
        format!("{}/connect", exelyn_origin(cfg))
    } else {
        verification_uri
    };
    let verification_uri_complete = if complete.is_empty() {
        format!(
            "{verification_uri}?code={}",
            urlencoding::encode(&user_code)
        )
    } else {
        complete
    };
    Ok(DeviceCode {
        device_code,
        user_code,
        verification_uri_complete,
        expires_in: value
            .get("expires_in")
            .and_then(Value::as_u64)
            .unwrap_or(900),
        interval: value
            .get("interval")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .max(1),
    })
}

pub async fn poll_exelyn_device(cfg: &Config, code: &DeviceCode) -> Result<String> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let url = format!("{}/api/auth/device/token", exelyn_origin(cfg));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(code.expires_in.max(30));
    loop {
        if tokio::time::Instant::now() >= deadline {
            anyhow::bail!("timed out waiting for EXELYN device authorization");
        }
        let resp = http
            .post(&url)
            .json(&json!({"device_code": code.device_code}))
            .send()
            .await
            .with_context(|| format!("POST {url}"))?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        let value: Value = serde_json::from_str(&body).unwrap_or_else(|_| json!({"error": body}));
        if let Some(token) = value
            .get("access_token")
            .or_else(|| value.get("token"))
            .or_else(|| value.get("api_key"))
            .and_then(Value::as_str)
        {
            if !token.trim().is_empty() {
                return Ok(token.to_string());
            }
        }
        let error = value
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if error == "authorization_pending"
            || error == "slow_down"
            || value.get("approved") == Some(&json!(false))
        {
            tokio::time::sleep(Duration::from_secs(code.interval)).await;
            continue;
        }
        if !status.is_success() {
            anyhow::bail!(
                "EXELYN token endpoint returned {}: {}",
                status,
                truncate(&body, 400)
            );
        }
        anyhow::bail!("EXELYN authorization failed: {}", truncate(&body, 400));
    }
}

pub async fn start_legacy_device(cfg: &Config) -> Result<DeviceCode> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let base = cfg.provider.portal_url().trim_end_matches('/');
    let url = format!("{base}/api/oauth/device/code");
    let resp = http
        .post(&url)
        .form(&[("client_id", concat!("her", "mes", "-cli"))])
        .send()
        .await
        .with_context(|| format!("POST {url}"))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!(
            "Legacy Portal device-code endpoint returned {}: {}",
            status,
            truncate(&body, 400)
        );
    }
    let value: Value =
        serde_json::from_str(&body).context("parse Legacy Portal device-code response")?;
    let device_code = text_field(&value, &["device_code", "deviceCode"]);
    let user_code = text_field(&value, &["user_code", "userCode"]);
    let verification_uri = text_field(&value, &["verification_uri", "verificationUrl"]);
    let complete = text_field(
        &value,
        &["verification_uri_complete", "verificationUrlComplete"],
    );
    if device_code.is_empty() || user_code.is_empty() {
        anyhow::bail!("Legacy Portal device-code response did not include a device code");
    }
    let verification_uri = if verification_uri.is_empty() {
        format!("{base}/login")
    } else {
        verification_uri
    };
    let verification_uri_complete = if complete.is_empty() {
        format!(
            "{verification_uri}?user_code={}",
            urlencoding::encode(&user_code)
        )
    } else {
        complete
    };
    Ok(DeviceCode {
        device_code,
        user_code,
        verification_uri_complete,
        expires_in: value
            .get("expires_in")
            .and_then(Value::as_u64)
            .unwrap_or(900),
        interval: value
            .get("interval")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .max(1),
    })
}

pub async fn poll_legacy_device(cfg: &Config, code: &DeviceCode) -> Result<String> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let base = cfg.provider.portal_url().trim_end_matches('/');
    let url = format!("{base}/api/oauth/token");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(code.expires_in.max(30));
    loop {
        if tokio::time::Instant::now() >= deadline {
            anyhow::bail!("timed out waiting for Legacy Portal device authorization");
        }
        let resp = http
            .post(&url)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("client_id", concat!("her", "mes", "-cli")),
                ("device_code", &code.device_code),
            ])
            .send()
            .await
            .with_context(|| format!("POST {url}"))?;
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        let value: Value = serde_json::from_str(&body).unwrap_or_else(|_| json!({"error": body}));
        if let Some(token) = value.get("access_token").and_then(Value::as_str) {
            if !token.trim().is_empty() {
                return Ok(token.to_string());
            }
        }
        let error = value
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if error == "authorization_pending" || error == "slow_down" {
            tokio::time::sleep(Duration::from_secs(code.interval)).await;
            continue;
        }
        if !status.is_success() {
            anyhow::bail!(
                "Legacy Portal token endpoint returned {}: {}",
                status,
                truncate(&body, 400)
            );
        }
        anyhow::bail!(
            "Legacy Portal authorization failed: {}",
            truncate(&body, 400)
        );
    }
}

fn text_field(value: &Value, names: &[&str]) -> String {
    for name in names {
        if let Some(text) = value.get(*name).and_then(Value::as_str) {
            if !text.trim().is_empty() {
                return text.trim().to_string();
            }
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_parse_wrapped_and_bare() {
        let wrapped = r#"{"data":[{"id":"openai/gpt-5","name":"GPT-5"},{"id":"a"}]}"#;
        let models = parse_models(wrapped).unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[1].id, "openai/gpt-5");
    }

    #[test]
    fn free_models_sort_first() {
        let body = r#"{"data":[{"id":"aion-labs/paid"},{"id":"kilo-auto/free","isFree":true},{"id":"vendor/model:free"}]}"#;
        let models = parse_models(body).unwrap();
        assert_eq!(models[0].id, "kilo-auto/free");
        assert_eq!(models[1].id, "vendor/model:free");
        assert!(models[0].free);
        assert!(models[1].free);
        assert!(!models[2].free);
    }

    #[test]
    fn base_urls_are_the_five_approved_gateways() {
        assert_eq!(
            ProviderKind::Exelyn.base_url(),
            "https://exelyn-ai-cloud.vercel.app/api/v1"
        );
        assert_eq!(
            ProviderKind::Legacy.base_url(),
            concat!("https://inference-api.nous", "research.com/v1")
        );
        assert_eq!(
            ProviderKind::OpenRouter.base_url(),
            "https://openrouter.ai/api/v1"
        );
        assert_eq!(
            ProviderKind::OpenCode.base_url(),
            "https://opencode.ai/zen/v1"
        );
        assert_eq!(
            ProviderKind::Kilo.base_url(),
            "https://ai-gateway.kilo.ai/api/v1"
        );
    }
}
