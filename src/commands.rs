use laravel::config::Section;
use laravel::console::{Console, command};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::config::McpConfig;
use crate::server::Server;

/// Serve the application's tools to an AI agent over standard input and output
#[command("mcp:serve")]
pub async fn serve(config: Section<McpConfig>) -> laravel::Result<()> {
    let server = Server::new(
        laravel::config::config().app.name.clone(),
        config.allow_writes,
    );
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut output = tokio::io::stdout();

    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = server.answer_line(&line).await {
            output.write_all(answer.as_bytes()).await?;
            output.write_all(b"\n").await?;
            output.flush().await?;
        }
    }

    Ok(())
}

/// List the tools AI agents are offered
#[command("mcp:tools")]
pub async fn tools(config: Section<McpConfig>, console: &mut Console) {
    let all = crate::tools();
    if all.is_empty() {
        console.warn("No tools are registered.");
        return;
    }

    let rows: Vec<[String; 2]> = all
        .iter()
        .map(|tool| {
            let offered = match (tool.changes_something(), config.allow_writes) {
                (false, _) => "reads",
                (true, true) => "writes",
                (true, false) => "writes, off (MCP_ALLOW_WRITES)",
            };
            [tool.name().to_owned(), offered.to_owned()]
        })
        .collect();

    console.table(["Tool", "Offered"], rows);
}

/// Set the application up for AI agents: the skills of its packages, and the server for Claude Code
#[command("mcp:install")]
pub async fn install(console: &mut Console) -> laravel::Result<()> {
    let base = laravel::config::config().app.base_path.clone();

    for (name, contents) in crate::skills() {
        // A skill's name becomes a directory, so it has to be a plain name.
        if name.is_empty()
            || !name.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '-' | '_')
            })
        {
            console.warn(format!(
                "The skill `{name}` was skipped: its name isn't a plain one."
            ));
            continue;
        }
        let directory = base.join(".agents/skills").join(&name);
        tokio::fs::create_dir_all(&directory).await?;
        tokio::fs::write(directory.join("SKILL.md"), contents).await?;
        console.line(format!("Skill written: .agents/skills/{name}/SKILL.md"));
    }

    let path = base.join(".mcp.json");
    let mut settings: serde_json::Value = match tokio::fs::read(&path).await {
        Ok(existing) => serde_json::from_slice(&existing).map_err(|error| {
            std::io::Error::other(format!(
                ".mcp.json isn't valid JSON, and was left alone: {error}"
            ))
        })?,
        Err(_) => serde_json::json!({}),
    };
    if !settings.is_object() {
        return Err(
            std::io::Error::other(".mcp.json isn't a JSON object, and was left alone.").into(),
        );
    }
    if !settings["mcpServers"].is_object() {
        settings["mcpServers"] = serde_json::json!({});
    }
    settings["mcpServers"][SERVER] =
        serde_json::json!({ "command": "cargo", "args": ["run", "--quiet", "--", "mcp:serve"] });
    tokio::fs::write(
        &path,
        serde_json::to_string_pretty(&settings).unwrap_or_default() + "\n",
    )
    .await?;
    console.line(format!("Server `{SERVER}` written: .mcp.json"));

    console.success("Open the application in Claude Code and allow the server. Its tools are listed by `mcp:tools`.");

    Ok(())
}

/// The name agents know the application's server by.
const SERVER: &str = "app";
