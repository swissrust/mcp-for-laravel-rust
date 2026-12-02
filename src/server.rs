use serde_json::{Value, json};

use crate::tool::{self, Tool};

/// The protocol versions the server speaks, newest first.
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// Answers the messages of the Model Context Protocol with the registered tools.
#[derive(Debug, Clone)]
pub struct Server {
    name: String,
    allow_writes: bool,
}

/// How many messages one request may hold. Each may call a tool, and one request must not
/// start hundreds of them.
const LARGEST_BATCH: usize = 20;

impl Server {
    /// A server that introduces itself with the application's name.
    pub fn new(name: impl Into<String>, allow_writes: bool) -> Self {
        Self {
            name: name.into(),
            allow_writes,
        }
    }

    /// The tools agents are offered: all that only read, and with writes allowed, the rest.
    pub fn tools(&self) -> Vec<Tool> {
        tool::tools()
            .into_iter()
            .filter(|tool| self.allow_writes || !tool.changes_something())
            .collect()
    }

    /// Answers one line a client sent. `None` when the line needs no answer.
    pub async fn answer_line(&self, line: &str) -> Option<String> {
        let answer = match serde_json::from_str::<Value>(line) {
            Ok(message) => self.answer(message).await?,
            Err(_) => failure(Value::Null, -32700, "The message isn't JSON."),
        };

        Some(answer.to_string())
    }

    /// Answers one JSON-RPC message, or a batch of them. `None` for notifications, which need
    /// no answer.
    pub async fn answer(&self, message: Value) -> Option<Value> {
        if let Value::Array(batch) = message {
            if batch.len() > LARGEST_BATCH {
                return Some(failure(
                    Value::Null,
                    -32600,
                    "The batch holds more messages than the server answers at once.",
                ));
            }
            let mut answers = Vec::new();
            for message in batch {
                answers.extend(self.answer_one(message).await);
            }
            return (!answers.is_empty()).then_some(Value::Array(answers));
        }

        self.answer_one(message).await
    }

    async fn answer_one(&self, message: Value) -> Option<Value> {
        let id = message.get("id").cloned().filter(|id| !id.is_null());
        let Some(method) = message["method"].as_str() else {
            // An answer to something the server asked, which it never does.
            return id.map(|id| failure(id, -32600, "The message has no method."));
        };
        // Without an ID it is a notification: nothing to answer, whatever it says.
        let id = id?;

        Some(match method {
            "initialize" => success(id, self.introduction(&message["params"])),
            "ping" => success(id, json!({})),
            "tools/list" => {
                let tools: Vec<Value> = self.tools().iter().map(Tool::described).collect();
                success(id, json!({ "tools": tools }))
            }
            "tools/call" => self.call(id, &message["params"]).await,
            _ => failure(
                id,
                -32601,
                &format!("The method `{method}` isn't supported."),
            ),
        })
    }

    fn introduction(&self, params: &Value) -> Value {
        let asked = params["protocolVersion"].as_str().unwrap_or_default();
        let version = VERSIONS
            .iter()
            .find(|version| **version == asked)
            .unwrap_or(&VERSIONS[0]);

        json!({
            "protocolVersion": version,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": self.name, "version": env!("CARGO_PKG_VERSION") },
        })
    }

    async fn call(&self, id: Value, params: &Value) -> Value {
        let name = params["name"].as_str().unwrap_or_default();
        let Some(tool) = self.tools().into_iter().find(|tool| tool.name() == name) else {
            return failure(id, -32602, &format!("There is no tool named `{name}`."));
        };
        let arguments = match &params["arguments"] {
            Value::Null => json!({}),
            arguments => arguments.clone(),
        };

        // What a tool reports as wrong goes to the agent as the tool's result, so it can read
        // it and try again differently.
        let result = match tool.call(arguments).await {
            Ok(Value::String(text)) => {
                json!({ "content": [{ "type": "text", "text": text }], "isError": false })
            }
            Ok(value) => {
                let text = serde_json::to_string_pretty(&value).unwrap_or_default();
                let mut result =
                    json!({ "content": [{ "type": "text", "text": text }], "isError": false });
                if value.is_object() {
                    result["structuredContent"] = value;
                }
                result
            }
            Err(problem) => {
                json!({ "content": [{ "type": "text", "text": problem }], "isError": true })
            }
        };

        success(id, result)
    }
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
