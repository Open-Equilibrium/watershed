use automerge::ROOT;

use crate::capability::{CapabilityRef, Kind};
use crate::capability_folder::{CLIS, FOLDERS};
use crate::capability_named::Named;
use crate::capability_set::SETS;
use crate::capability_transfer::{Items, Skills};
use crate::model::{self, NAME};
use crate::store::Store;
use crate::told_name::{ToldName, literal};
use crate::workspace::Workspace;
use crate::{FolderItem, Mutation, ToolChoice};

fn take_over_title(
    host: &str,
    instructions: &Items,
    skills: &Skills,
    mcp: &Items,
    sets: usize,
) -> String {
    let files = mcp.keys().map(|name| Kind::McpServer.stored_name(name));
    let mut names = instructions
        .keys()
        .chain(skills.keys())
        .cloned()
        .chain(files);
    if let (Some(only), None, 0) = (names.next(), names.next(), sets) {
        return format!("Took over {only} from {host}");
    }
    let parts: Vec<String> = [
        (instructions.len(), Kind::Instruction.word()),
        (skills.len(), Kind::Skill.word()),
        (mcp.len(), Kind::McpServer.word()),
        (sets, SETS.word),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, word)| {
        let plural = if count == 1 { "" } else { "s" };
        format!("{count} {word}{plural}")
    })
    .collect();
    let listed = match parts.as_slice() {
        [] => "nothing".to_string(),
        [one] => one.clone(),
        [head @ .., tail] => format!("{} and {tail}", head.join(", ")),
    };
    format!("Took over {listed} from {host}")
}

fn quoted(name: &str) -> String {
    format!("“{}”", literal(name))
}

fn title(label: Option<(Kind, String)>, mutation: &Mutation) -> String {
    let labelled = |verb: &str| {
        label.as_ref().map_or_else(
            || format!("{verb} a capability"),
            |(kind, name)| format!("{verb} the {} {name}", kind.word()),
        )
    };
    match mutation {
        Mutation::CreateCapabilities { .. } => "Created Capabilities".into(),
        Mutation::StartCapabilities => "Started Capabilities empty".into(),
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
            Some((_, name)) => format!("Edited {name}"),
            None => "Edited a file".into(),
        },
        Mutation::SetSkillDescription { .. } => labelled("Described"),
        Mutation::SetSkillByName { by_name, .. } => {
            let caller = if *by_name {
                "only the person"
            } else {
                "agents"
            };
            format!("{} for {caller} to use", labelled("Set"))
        }
        Mutation::TakeOver {
            host,
            instructions,
            skills,
            mcp_servers,
            sets,
        } => take_over_title(
            host,
            instructions,
            skills,
            mcp_servers,
            sets.usable().count(),
        ),
        _ => String::new(),
    }
}

fn item_of(mutation: &Mutation) -> Option<CapabilityRef> {
    match mutation {
        Mutation::RenameCapability { item, .. } | Mutation::DeleteCapability { item } => {
            Some(item.clone())
        }
        Mutation::SetCodeText { code, .. } => Some(CapabilityRef::Code(code.clone())),
        Mutation::SetSkillDescription { skill, .. } | Mutation::SetSkillByName { skill, .. } => {
            Some(CapabilityRef::Page(skill.clone()))
        }
        _ => None,
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn capability_title(&mut self, mutation: &Mutation) -> String {
        self.catalog_title(mutation).unwrap_or_else(|| {
            let label = item_of(mutation).and_then(|item| self.shown_label(&item));
            title(label, mutation)
        })
    }

    fn catalog_title(&mut self, mutation: &Mutation) -> Option<String> {
        Some(match mutation {
            Mutation::CreateSet { name, .. } => {
                format!("Created the capability set {}", quoted(name))
            }
            Mutation::RenameSet { name, .. } => {
                format!("Renamed a capability set to {}", quoted(name))
            }
            Mutation::DeleteSet { set } => {
                let set = self.name_in(&SETS, set.as_str());
                format!("Deleted the capability set {set}")
            }
            Mutation::SwitchSetEntry { set, entry, on } => {
                let (entry, set) = (self.item_name(entry), self.name_in(&SETS, set.as_str()));
                if *on {
                    format!("Added {entry} to {set}")
                } else {
                    format!("Removed {entry} from {set}")
                }
            }
            Mutation::SetTools { set, server, tools } => {
                let server = self.item_name(&CapabilityRef::Code(server.clone()));
                let set = self.name_in(&SETS, set.as_str());
                match tools {
                    ToolChoice::All => format!("Gave {set} all tools of {server}"),
                    ToolChoice::ReadOnly => format!("Limited {server} to reading in {set}"),
                    ToolChoice::Selected(_) => format!("Chose the tools of {server} in {set}"),
                }
            }
            Mutation::SetDefaultSet { set: Some(set) } => {
                let set = self.name_in(&SETS, set.as_str());
                format!("Made {set} the Default set")
            }
            Mutation::SetDefaultSet { set: None } => "Left no capability set as Default".into(),
            Mutation::NewCli { name, .. } => format!("Added the CLI {}", quoted(name)),
            Mutation::EditCli { name, .. } => format!("Edited the CLI {}", quoted(name)),
            Mutation::DeleteCli { cli } => {
                format!("Deleted the CLI {}", self.name_in(&CLIS, cli.as_str()))
            }
            Mutation::NewFolder { name, .. } => format!("Created the folder {}", quoted(name)),
            Mutation::RenameFolder { name, .. } => format!("Renamed a folder to {}", quoted(name)),
            Mutation::DeleteFolder { folder } => {
                let folder = self.name_in(&FOLDERS, folder.as_str());
                format!("Deleted the folder {folder}")
            }
            Mutation::MoveToFolder { item, folder } => {
                let item = match item {
                    FolderItem::Skill(page) => self.item_name(&CapabilityRef::Page(page.clone())),
                    FolderItem::Server(code) => self.item_name(&CapabilityRef::Code(code.clone())),
                    FolderItem::Cli(cli) => self.name_in(&CLIS, cli.as_str()),
                };
                match folder {
                    Some(folder) => {
                        let folder = self.name_in(&FOLDERS, folder.as_str());
                        format!("Moved {item} to the folder {folder}")
                    }
                    None => format!("Moved {item} out of its folder"),
                }
            }
            Mutation::SkipVersion { server, version } => {
                let server = self.item_name(&CapabilityRef::Code(server.clone()));
                format!("Skipped version {version} of {server}")
            }
            _ => return None,
        })
    }

    fn item_name(&mut self, item: &CapabilityRef) -> String {
        let label = self.shown_label(item);
        label.map_or_else(|| quoted(""), |(_, name)| name)
    }

    fn shown_label(&mut self, item: &CapabilityRef) -> Option<(Kind, String)> {
        let (kind, _) = self.capability_label(item).ok().flatten()?;
        Some((kind, ToldName::Capability(item.clone()).later()))
    }

    fn name_in(&mut self, named: &Named, id: &str) -> String {
        let name = self.catalog_doc().ok().and_then(|(doc, _)| {
            let map = model::child(doc, &ROOT, named.map)?;
            model::string(doc, &model::child(doc, &map, id)?, NAME)
        });
        quoted(&name.unwrap_or_default())
    }
}
