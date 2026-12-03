use std::future::Future;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::config::McpConfig;
use crate::prompt::{self, Prompt};
use crate::reply::Reply;
use crate::resource::{self, Resource};
use crate::tool::{self, Tool};

/// The protocol versions the server speaks, newest first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// How many messages one request may hold. Each may call a tool, and one request must not
/// start hundreds of them.
const LARGEST_BATCH: usize = 20;

/// Answers the messages of the Model Context Protocol with the registered tools, prompts,
/// and resources.
#[derive(Debug, Clone)]
pub struct Server {
    name: String,
    instructions: Option<String>,
    allow_writes: bool,
    timeout: Duration,
    largest_answer: usize,
}

impl Server {
    /// A server that introduces itself with the application's name. A handler gets 60
    /// seconds, and an answer may hold a mebibyte, unless said otherwise.
    pub fn new(name: impl Into<String>, allow_writes: bool) -> Self {
        Self {
            name: name.into(),
            instructions: None,
            allow_writes,
            timeout: Duration::from_secs(60),
            largest_answer: 1024 * 1024,
        }
    }

    /// The server the application's configuration describes.
    pub fn configured(config: &McpConfig) -> Self {
        let instructions = config
            .instructions
            .as_deref()
            .map(str::trim)
            .filter(|instructions| !instructions.is_empty());
        let server = Self::new(
            laravel::config::config().app.name.clone(),
            config.allow_writes,
        )
        .timeout(Duration::from_secs(config.timeout_seconds.max(1)))
        .largest_answer(config.largest_answer);

        match instructions {
            Some(instructions) => server.instructions(instructions),
            None => server,
        }
    }

    /// Tells agents what the server is for and how to use it. Clients hand it to the model
    /// when they connect.
    pub fn instructions(mut self, instructions: impl Into<String>) -> Self {
        self.instructions = Some(instructions.into());
        self
    }

    /// How long a handler may take before it is stopped.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// How many bytes one answer may hold. A larger one is replaced by a message that tells
    /// the agent to ask for less.
    pub fn largest_answer(mut self, bytes: usize) -> Self {
        self.largest_answer = bytes;
        self
    }

    /// The tools agents are offered: all that only read, and with writes allowed, the rest.
    pub fn tools(&self) -> Vec<Tool> {
        tool::tools()
            .into_iter()
            .filter(|tool| self.allow_writes || !tool.changes_something())
            .filter(Tool::is_offered)
            .collect()
    }

    /// The prompts people are offered.
    pub fn prompts(&self) -> Vec<Prompt> {
        prompt::prompts()
            .into_iter()
            .filter(Prompt::is_offered)
            .collect()
    }

    /// The resources agents are offered.
    pub fn resources(&self) -> Vec<Resource> {
        resource::resources()
            .into_iter()
            .filter(Resource::is_offered)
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
        let params = &message["params"];

        Some(match method {
            "initialize" => success(id, self.introduction(params)),
            "ping" => success(id, json!({})),
            "tools/list" => {
                let tools: Vec<Value> = self.tools().iter().map(Tool::described).collect();
                success(id, json!({ "tools": tools }))
            }
            "tools/call" => self.call(id, params).await,
            "prompts/list" => {
                let prompts: Vec<Value> = self.prompts().iter().map(Prompt::described).collect();
                success(id, json!({ "prompts": prompts }))
            }
            "prompts/get" => self.prompt(id, params).await,
            "resources/list" => success(id, json!({ "resources": self.described(false) })),
            "resources/templates/list" => {
                success(id, json!({ "resourceTemplates": self.described(true) }))
            }
            "resources/read" => self.read(id, params).await,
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

        let mut capabilities = json!({ "tools": {} });
        if !prompt::prompts().is_empty() {
            capabilities["prompts"] = json!({});
        }
        if !resource::resources().is_empty() {
            capabilities["resources"] = json!({});
        }

        let mut introduction = json!({
            "protocolVersion": version,
            "capabilities": capabilities,
            "serverInfo": { "name": self.name, "version": env!("CARGO_PKG_VERSION") },
        });
        if let Some(instructions) = &self.instructions {
            introduction["instructions"] = json!(instructions);
        }
        introduction
    }

    fn described(&self, templates: bool) -> Vec<Value> {
        self.resources()
            .iter()
            .filter(|resource| resource.is_template() == templates)
            .map(Resource::described)
            .collect()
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
        let writes = tool.changes_something();
        let started = Instant::now();

        // What a tool reports as wrong goes to the agent as the tool's result, so it can read
        // it and try again differently.
        let reply = match self
            .guarded(async move { tool.call(arguments).await })
            .await
        {
            Ok(reply) if reply.size() > self.largest_answer => Reply::error(self.too_large()),
            Ok(reply) => reply,
            Err(problem) => Reply::error(problem),
        };

        tracing::info!(
            target: "mcp",
            tool = name,
            writes,
            failed = reply.is_error(),
            milliseconds = started.elapsed().as_millis() as u64,
            "tool called"
        );

        success(id, reply.into_result())
    }

    async fn prompt(&self, id: Value, params: &Value) -> Value {
        let name = params["name"].as_str().unwrap_or_default();
        let Some(prompt) = self
            .prompts()
            .into_iter()
            .find(|prompt| prompt.name() == name)
        else {
            return failure(id, -32602, &format!("There is no prompt named `{name}`."));
        };
        let arguments = match &params["arguments"] {
            Value::Null => json!({}),
            arguments => arguments.clone(),
        };

        match self
            .guarded(async move { prompt.get(arguments).await })
            .await
        {
            Ok(result) => success(id, result),
            Err(problem) => failure(id, -32602, &problem),
        }
    }

    async fn read(&self, id: Value, params: &Value) -> Value {
        let uri = params["uri"].as_str().unwrap_or_default();
        // An address that is registered as it stands wins over a template it also fits.
        let resources = self.resources();
        let found = resources
            .iter()
            .filter(|resource| !resource.is_template())
            .chain(resources.iter().filter(|resource| resource.is_template()))
            .find_map(|resource| Some((resource.clone(), resource.asked_by(uri)?)));
        let Some((resource, asked)) = found else {
            return failure(id, -32002, &format!("There is no resource at `{uri}`."));
        };

        let largest = self.largest_answer;
        let read = self.guarded(async move { resource.read_within(asked, largest).await });
        match read.await {
            Ok(Some(result)) => success(id, result),
            Ok(None) => failure(id, -32603, &self.too_large()),
            Err(problem) => failure(id, -32603, &problem),
        }
    }

    /// Runs a handler on its own task, so that neither a panic nor a handler that never
    /// finishes takes the server down with it.
    async fn guarded<T, F>(&self, work: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, String>> + Send + 'static,
    {
        // The task keeps the application's context, so a handler still reaches the container,
        // the configuration, and the database.
        let mut task = match laravel::context::Context::current() {
            Some(context) => tokio::spawn(context.scope(work)),
            None => tokio::spawn(work),
        };

        match tokio::time::timeout(self.timeout, &mut task).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(error)) => {
                tracing::error!(target: "mcp", %error, "a handler failed unexpectedly");
                Err("It failed unexpectedly. The application's log says more.".to_owned())
            }
            Err(_) => {
                task.abort();
                Err(format!(
                    "It took longer than {} seconds and was stopped.",
                    self.timeout.as_secs()
                ))
            }
        }
    }

    fn too_large(&self) -> String {
        format!(
            "The answer is larger than {} bytes, which is more than the server sends at once. Ask for less: filter, or ask page by page.",
            self.largest_answer
        )
    }
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
