use meta_harness_core::{Change, McpServer};

use crate::api::session::{AgentHost, run};
use crate::api::skills::is_ours;

pub struct BridgeCentralConfig {
    pub instructions: Vec<BridgeConfigItem>,
    pub skills: Vec<BridgeConfigItem>,
    pub mcp_servers: Vec<BridgeConfigItem>,
}

pub struct BridgeConfigItem {
    pub name: String,
    pub text: String,
    pub liquid: bool,
}

pub fn central_config() -> Result<BridgeCentralConfig, String> {
    central_config_with(&AgentHost::connect(None)?)
}

pub fn central_config_propose_instruction(
    name: String,
    text: String,
    base: Option<String>,
) -> Result<bool, String> {
    propose_instruction_with(&AgentHost::connect(None)?, &name, &text, base.as_deref())
}

pub fn central_config_propose_skill(
    name: String,
    text: String,
    base: Option<String>,
) -> Result<bool, String> {
    propose_skill_with(&AgentHost::connect(None)?, &name, &text, base.as_deref())
}

pub(crate) fn central_config_with(host: &AgentHost) -> Result<BridgeCentralConfig, String> {
    let blocks = run(host.host.config())?.blocks;
    let mut mcp_servers = Vec::new();
    for (name, server) in blocks.mcp_servers {
        mcp_servers.push(BridgeConfigItem {
            name,
            text: serde_json::to_string_pretty(&redact(server))
                .map_err(|error| error.to_string())?,
            liquid: false,
        });
    }
    Ok(BridgeCentralConfig {
        instructions: blocks
            .instructions
            .into_iter()
            .map(|(name, text)| BridgeConfigItem {
                name,
                text,
                liquid: false,
            })
            .collect(),
        skills: blocks
            .skills
            .into_iter()
            .map(|(name, files)| BridgeConfigItem {
                text: files.get("SKILL.md").cloned().unwrap_or_default(),
                liquid: is_ours(&name),
                name,
            })
            .collect(),
        mcp_servers,
    })
}

pub(crate) fn propose_instruction_with(
    host: &AgentHost,
    name: &str,
    text: &str,
    base: Option<&str>,
) -> Result<bool, String> {
    let current = run(host.host.config())?.blocks.instructions.remove(name);
    if current.as_deref() != base {
        return Ok(false);
    }
    let change = Change::Instruction {
        name: name.to_owned(),
        text: Some(text.to_owned()),
    };
    propose(host, &format!("Update instruction {name}"), change)?;
    Ok(true)
}

pub(crate) fn propose_skill_with(
    host: &AgentHost,
    name: &str,
    text: &str,
    base: Option<&str>,
) -> Result<bool, String> {
    if is_ours(name) {
        return Err(format!(
            "{name} is one of Liquid's own skills, which Liquid keeps current."
        ));
    }
    let files = run(host.host.config())?.blocks.skills.remove(name);
    let current = files
        .as_ref()
        .map(|files| files.get("SKILL.md").map_or("", String::as_str));
    if current != base {
        return Ok(false);
    }
    let mut files = files.unwrap_or_default();
    files.insert("SKILL.md".to_owned(), text.to_owned());
    let change = Change::Skill {
        name: name.to_owned(),
        files: Some(files),
    };
    propose(host, &format!("Update skill {name}"), change)?;
    Ok(true)
}

fn propose(host: &AgentHost, summary: &str, change: Change) -> Result<(), String> {
    let number = run(host.host.propose(summary, vec![change]))?;
    run(host.host.approve(number)).map(drop).inspect_err(|_| {
        let _ = run(host.host.reject(number));
    })
}

const REDACTED: &str = "••••";

fn redact(server: McpServer) -> McpServer {
    match server {
        McpServer::Command { command, args, env } => McpServer::Command {
            command: program_name(&command),
            args: args.iter().map(|_| REDACTED.to_owned()).collect(),
            env: env
                .into_keys()
                .map(|key| (key, REDACTED.to_owned()))
                .collect(),
        },
        McpServer::Url { url } => McpServer::Url {
            url: redact_url(&url),
        },
    }
}

fn program_name(command: &str) -> String {
    command
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn redact_url(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return REDACTED.to_owned();
    };
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let (name, port) = host.split_once(':').unwrap_or((host, ""));
    let name_ok = !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'.');
    if !matches!(scheme, "http" | "https")
        || !name_ok
        || !port.bytes().all(|byte| byte.is_ascii_digit())
    {
        return REDACTED.to_owned();
    }
    format!("{scheme}://{host}")
}
