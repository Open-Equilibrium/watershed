use std::collections::BTreeMap;

use crate::Mutation;
use crate::capability::{CapabilityRef, Kind};

pub(crate) type Items = BTreeMap<String, Option<String>>;
pub(crate) type Skills = BTreeMap<String, Option<BTreeMap<String, String>>>;

fn take_over_title(host: &str, instructions: &Items, skills: &Skills, mcp: &Items) -> String {
    let files = mcp.keys().map(|name| Kind::McpServer.stored_name(name));
    let mut names = instructions
        .keys()
        .chain(skills.keys())
        .cloned()
        .chain(files);
    if let (Some(only), None) = (names.next(), names.next()) {
        return format!("Took over {only} from {host}");
    }
    let parts: Vec<String> = [
        (instructions.len(), Kind::Instruction),
        (skills.len(), Kind::Skill),
        (mcp.len(), Kind::McpServer),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, kind)| {
        let plural = if count == 1 { "" } else { "s" };
        format!("{count} {}{plural}", kind.word())
    })
    .collect();
    let listed = match parts.as_slice() {
        [] => "nothing".to_string(),
        [one] => one.clone(),
        [head @ .., tail] => format!("{} and {tail}", head.join(", ")),
    };
    format!("Took over {listed} from {host}")
}

pub(crate) fn title(label: Option<(Kind, String)>, mutation: &Mutation) -> String {
    let quoted = |name: &str| format!("“{name}”");
    let labelled = |verb: &str| {
        label.as_ref().map_or_else(
            || format!("{verb} a capability"),
            |(kind, name)| format!("{verb} the {} {}", kind.word(), quoted(name)),
        )
    };
    match mutation {
        Mutation::CreateCapabilities { .. } => "Created Capabilities".into(),
        Mutation::NewInstruction { .. } => "Created an instruction".into(),
        Mutation::NewSkill { name, .. } => format!("Created the skill {}", quoted(name)),
        Mutation::AddSkillFile { path, .. } => format!("Added {}", quoted(path)),
        Mutation::NewMcpServer { name, .. } => {
            format!("Created the MCP server {}", quoted(&format!("{name}.json")))
        }
        Mutation::RenameCapability { name, .. } => match &label {
            Some((kind, _)) => format!("Renamed the {} to {}", kind.word(), quoted(name)),
            None => format!("Renamed to {}", quoted(name)),
        },
        Mutation::DeleteCapability { .. } => labelled("Deleted"),
        Mutation::SetCodeText { .. } => match &label {
            Some((_, name)) => format!("Edited {}", quoted(name)),
            None => "Edited a file".into(),
        },
        Mutation::SetSkillDescription { .. } => labelled("Described"),
        Mutation::TakeOver {
            host,
            instructions,
            skills,
            mcp_servers,
        } => take_over_title(host, instructions, skills, mcp_servers),
        _ => String::new(),
    }
}

pub(crate) fn item_of(mutation: &Mutation) -> Option<CapabilityRef> {
    match mutation {
        Mutation::RenameCapability { item, .. } | Mutation::DeleteCapability { item } => {
            Some(item.clone())
        }
        Mutation::SetCodeText { code, .. } => Some(CapabilityRef::Code(code.clone())),
        Mutation::SetSkillDescription { skill, .. } => Some(CapabilityRef::Page(skill.clone())),
        _ => None,
    }
}
