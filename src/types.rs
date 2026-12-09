use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Message {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl Message {
    pub fn system(text: impl Into<String>) -> Self {
        Self {
            role: "system".into(),
            content: Some(text.into()),
            ..Default::default()
        }
    }

    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: Some(text.into()),
            ..Default::default()
        }
    }

    pub fn tool(
        tool_call_id: impl Into<String>,
        _name: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            role: "tool".into(),
            content: Some(content.into()),
            tool_call_id: Some(tool_call_id.into()),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type", default = "tool_type")]
    pub kind: String,
    pub function: ToolFunction,
}

fn tool_type() -> String {
    "function".into()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ToolFunction {
    pub name: String,
    pub arguments: String,
}

#[derive(Clone, Debug)]
pub struct ToolOutcome {
    pub ok: bool,
    pub content: String,
    pub display: String,
}

impl ToolOutcome {
    pub fn ok(content: impl Into<String>, display: impl Into<String>) -> Self {
        Self {
            ok: true,
            content: content.into(),
            display: display.into(),
        }
    }

    pub fn err(content: impl Into<String>, display: impl Into<String>) -> Self {
        Self {
            ok: false,
            content: content.into(),
            display: display.into(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum AgentEvent {
    TextDelta {
        agent: String,
        text: String,
    },
    ToolStart {
        agent: String,
        id: String,
        name: String,
        args: String,
    },
    ToolResult {
        id: String,
        ok: bool,
        output: String,
    },
    ApprovalRequest {
        agent: String,
        id: String,
        tool: String,
        command: String,
        reason: String,
    },
    ApprovalResolved {
        approved: bool,
    },
    AgentSpawned {
        agent: String,
        role: String,
    },
    AgentStatus {
        agent: String,
        state: String,
        detail: String,
    },
    AgentDone {
        agent: String,
        summary: String,
    },
    TurnDone {
        agent: String,
    },
    Notice(String),
    ProactiveReport {
        text: String,
        audio: Option<Vec<u8>>,
    },
    Reminder {
        text: String,
        audio: Option<Vec<u8>>,
    },
    Error(String),
}
