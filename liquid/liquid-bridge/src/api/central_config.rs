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

pub fn central_config_propose_instruction(name: String, text: String) -> Result<(), String> {
    propose_instruction_with(&AgentHost::connect(None)?, &name, &text)
}

pub fn central_config_propose_skill(name: String, text: String) -> Result<(), String> {
    propose_skill_with(&AgentHost::connect(None)?, &name, &text)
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
) -> Result<(), String> {
    let change = Change::Instruction {
        name: name.to_owned(),
        text: Some(text.to_owned()),
    };
    propose(host, &format!("Update instruction {name}"), change)
}

pub(crate) fn propose_skill_with(host: &AgentHost, name: &str, text: &str) -> Result<(), String> {
    if is_ours(name) {
        return Err(format!(
            "{name} is one of Liquid's own skills, which Liquid keeps current."
        ));
    }
    let mut files = run(host.host.config())?
        .blocks
        .skills
        .remove(name)
        .unwrap_or_default();
    files.insert("SKILL.md".to_owned(), text.to_owned());
    let change = Change::Skill {
        name: name.to_owned(),
        files: Some(files),
    };
    propose(host, &format!("Update skill {name}"), change)
}

fn propose(host: &AgentHost, summary: &str, change: Change) -> Result<(), String> {
    let number = run(host.host.propose(summary, vec![change]))?;
    run(host.host.approve(number)).map(drop)
}

const REDACTED: &str = "••••";
const SECRET_WORDS: [&str; 5] = ["token", "key", "secret", "password", "bearer"];

fn redact(server: McpServer) -> McpServer {
    match server {
        McpServer::Command { command, args, env } => McpServer::Command {
            command,
            args: redact_args(args),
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

fn redact_args(args: Vec<String>) -> Vec<String> {
    let mut after_secret_flag = false;
    args.into_iter()
        .map(|arg| {
            let lower = arg.to_ascii_lowercase();
            let secret = SECRET_WORDS.iter().any(|word| lower.contains(word));
            let hidden = after_secret_flag || secret;
            after_secret_flag = secret && arg.starts_with('-');
            if hidden { REDACTED.to_owned() } else { arg }
        })
        .collect()
}

fn redact_url(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or_default();
    let start = url.find("://").map_or(0, |at| at + 3);
    let (scheme, rest) = url.split_at(start);
    let end = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    format!("{scheme}{host}{path}")
}
