use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock};

use serde_json::{Value, json};

type Answer = Pin<Box<dyn Future<Output = Result<Value, String>> + Send>>;
type Handler = Arc<dyn Fn(Value) -> Answer + Send + Sync>;

/// Something an agent can call.
///
/// ```
/// use mcp::Tool;
/// use serde_json::json;
///
/// let tool = Tool::new("orders_count", "How many orders were placed on a day.")
///     .text("day", "The day, as YYYY-MM-DD.")
///     .handle(|arguments| async move {
///         let day = arguments["day"].as_str().unwrap_or_default().to_owned();
///
///         Ok(json!({ "day": day, "orders": 12 }))
///     });
///
/// assert_eq!(tool.name(), "orders_count");
/// ```
#[derive(Clone)]
pub struct Tool {
    name: String,
    description: String,
    properties: serde_json::Map<String, Value>,
    required: Vec<String>,
    writes: bool,
    handler: Handler,
}

impl Tool {
    /// A tool with its name, as agents call it, and a description that tells an agent when to
    /// use it. The name may hold letters, digits, `_`, and `-`.
    pub fn new(name: &str, description: &str) -> Self {
        Self {
            name: name.to_owned(),
            description: description.to_owned(),
            properties: serde_json::Map::new(),
            required: Vec::new(),
            writes: false,
            handler: Arc::new(|_| Box::pin(async { Err("The tool does nothing yet.".to_owned()) })),
        }
    }

    /// A required text argument.
    pub fn text(self, name: &str, description: &str) -> Self {
        self.argument(
            name,
            json!({ "type": "string", "description": description }),
            true,
        )
    }

    /// An optional text argument.
    pub fn optional_text(self, name: &str, description: &str) -> Self {
        self.argument(
            name,
            json!({ "type": "string", "description": description }),
            false,
        )
    }

    /// A required number argument.
    pub fn number(self, name: &str, description: &str) -> Self {
        self.argument(
            name,
            json!({ "type": "number", "description": description }),
            true,
        )
    }

    /// An optional number argument.
    pub fn optional_number(self, name: &str, description: &str) -> Self {
        self.argument(
            name,
            json!({ "type": "number", "description": description }),
            false,
        )
    }

    /// An optional yes-or-no argument.
    pub fn flag(self, name: &str, description: &str) -> Self {
        self.argument(
            name,
            json!({ "type": "boolean", "description": description }),
            false,
        )
    }

    /// An argument described by any JSON Schema.
    pub fn argument(mut self, name: &str, schema: Value, required: bool) -> Self {
        self.properties.insert(name.to_owned(), schema);
        if required {
            self.required.push(name.to_owned());
        }
        self
    }

    /// Marks the tool as one that changes something. Such tools are only offered with
    /// `MCP_ALLOW_WRITES=true`.
    pub fn writes(mut self) -> Self {
        self.writes = true;
        self
    }

    /// What the tool does. It gets the arguments as a JSON object, and answers with JSON, or
    /// with a message that tells the agent what went wrong.
    pub fn handle<F, Fut>(mut self, handler: F) -> Self
    where
        F: Fn(Value) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Value, String>> + Send + 'static,
    {
        self.handler = Arc::new(move |arguments| Box::pin(handler(arguments)));
        self
    }

    /// The tool's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the tool changes something.
    pub fn changes_something(&self) -> bool {
        self.writes
    }

    pub(crate) async fn call(&self, arguments: Value) -> Result<Value, String> {
        if let Some(missing) = self
            .required
            .iter()
            .find(|name| arguments.get(name.as_str()).is_none_or(Value::is_null))
        {
            return Err(format!("The argument `{missing}` is required."));
        }

        (self.handler)(arguments).await
    }

    pub(crate) fn described(&self) -> Value {
        json!({
            "name": self.name,
            "description": self.description,
            "inputSchema": { "type": "object", "properties": self.properties, "required": self.required },
            "annotations": { "readOnlyHint": !self.writes },
        })
    }
}

impl std::fmt::Debug for Tool {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Tool")
            .field("name", &self.name)
            .field("writes", &self.writes)
            .finish_non_exhaustive()
    }
}

static TOOLS: RwLock<BTreeMap<String, Tool>> = RwLock::new(BTreeMap::new());

/// Offers a tool to agents. Call it from a service provider's `register`. A tool registered
/// under a name that is taken replaces the earlier one.
pub fn register(tool: Tool) {
    TOOLS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(tool.name.clone(), tool);
}

/// Every registered tool, by name.
pub fn tools() -> Vec<Tool> {
    TOOLS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .values()
        .cloned()
        .collect()
}

static SKILLS: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

/// Offers an agent skill: instructions, as a `SKILL.md`, that tell a coding agent how to work
/// with a package. `mcp:install` writes them to the application's `.agents/skills`.
pub fn skill(name: &str, contents: &str) {
    SKILLS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(name.to_owned(), contents.to_owned());
}

/// Every registered skill: its name and its `SKILL.md`.
pub fn skills() -> Vec<(String, String)> {
    SKILLS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .into_iter()
        .collect()
}
