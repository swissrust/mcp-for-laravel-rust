use laravel::config::Section;
use laravel::console::{Console, command};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::config::McpConfig;
use crate::server::Server;

/// Serve the application's tools, prompts, and resources to an AI agent over standard input and output
#[command("mcp:serve")]
pub async fn serve(config: Section<McpConfig>) -> laravel::Result<()> {
    let server = Server::configured(&config);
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

/// List the tools, prompts, and resources AI agents are offered
#[command("mcp:tools")]
pub async fn tools(config: Section<McpConfig>, console: &mut Console) {
    let tools = crate::tools();
    let prompts = crate::prompts();
    let resources = crate::resources();
    if tools.is_empty() && prompts.is_empty() && resources.is_empty() {
        console.warn("No tools, prompts, or resources are registered.");
        return;
    }

    if !tools.is_empty() {
        let rows: Vec<[String; 2]> = tools
            .iter()
            .map(|tool| {
                let offered = match (
                    tool.is_offered(),
                    tool.changes_something(),
                    config.allow_writes,
                ) {
                    (false, _, _) => "off (its own condition)",
                    (true, false, _) => "reads",
                    (true, true, true) => "writes",
                    (true, true, false) => "writes, off (MCP_ALLOW_WRITES)",
                };
                [tool.name().to_owned(), offered.to_owned()]
            })
            .collect();
        console.table(["Tool", "Offered"], rows);
    }

    if !prompts.is_empty() {
        let rows: Vec<[String; 2]> = prompts
            .iter()
            .map(|prompt| [prompt.name().to_owned(), offered(prompt.is_offered())])
            .collect();
        console.table(["Prompt", "Offered"], rows);
    }

    if !resources.is_empty() {
        let rows: Vec<[String; 3]> = resources
            .iter()
            .map(|resource| {
                [
                    resource.name().to_owned(),
                    resource.address().to_owned(),
                    offered(resource.is_offered()),
                ]
            })
            .collect();
        console.table(["Resource", "Address", "Offered"], rows);
    }
}

fn offered(is_offered: bool) -> String {
    if is_offered {
        "yes"
    } else {
        "off (its own condition)"
    }
    .to_owned()
}

/// Open the MCP Inspector on the application's server, to try its tools by hand
#[command("mcp:inspector")]
pub async fn inspector(console: &mut Console) -> laravel::Result<()> {
    let application = std::env::current_exe()?;
    console.line("Starting the MCP Inspector with npx. It serves this application over standard input and output:");
    console.line(format!("  {} mcp:serve", application.display()));

    let status = tokio::process::Command::new("npx")
        .arg("--yes")
        .arg("@modelcontextprotocol/inspector")
        .arg(&application)
        .arg("mcp:serve")
        .status()
        .await
        .map_err(|error| {
            std::io::Error::other(format!(
                "npx couldn't be started, is Node.js installed? {error}"
            ))
        })?;
    if !status.success() {
        return Err(std::io::Error::other("The MCP Inspector stopped with an error.").into());
    }

    Ok(())
}

/// Set the application up for AI agents: the skills of its packages, and the server for Claude Code, Cursor, and VS Code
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

    let server =
        serde_json::json!({ "command": "cargo", "args": ["run", "--quiet", "--", "mcp:serve"] });
    add_server(&base, ".mcp.json", "mcpServers", server.clone(), console).await?;
    // Other editors are set up when the application already has their directory.
    if base.join(".cursor").is_dir() {
        add_server(
            &base,
            ".cursor/mcp.json",
            "mcpServers",
            server.clone(),
            console,
        )
        .await?;
    }
    if base.join(".vscode").is_dir() {
        let mut server = server;
        server["type"] = serde_json::json!("stdio");
        add_server(&base, ".vscode/mcp.json", "servers", server, console).await?;
    }

    console.success("Open the application in Claude Code and allow the server. Its tools are listed by `mcp:tools`.");

    Ok(())
}

/// Adds the server to a client's settings file, and keeps what is there.
async fn add_server(
    base: &std::path::Path,
    file: &str,
    key: &str,
    server: serde_json::Value,
    console: &mut Console,
) -> laravel::Result<()> {
    let path = base.join(file);
    let mut settings: serde_json::Value = match tokio::fs::read(&path).await {
        Ok(existing) => serde_json::from_slice(&existing).map_err(|error| {
            std::io::Error::other(format!(
                "{file} isn't valid JSON, and was left alone: {error}"
            ))
        })?,
        Err(_) => serde_json::json!({}),
    };
    if !settings.is_object() {
        return Err(std::io::Error::other(format!(
            "{file} isn't a JSON object, and was left alone."
        ))
        .into());
    }
    if !settings[key].is_object() {
        settings[key] = serde_json::json!({});
    }
    settings[key][SERVER] = server;
    tokio::fs::write(
        &path,
        serde_json::to_string_pretty(&settings).unwrap_or_default() + "\n",
    )
    .await?;
    console.line(format!("Server `{SERVER}` written: {file}"));

    Ok(())
}

/// The name agents know the application's server by.
const SERVER: &str = "app";
