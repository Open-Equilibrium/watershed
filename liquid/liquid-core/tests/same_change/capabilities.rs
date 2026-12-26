use super::*;
use liquid_core::{
    CapabilityRef, CliId, Created, FolderItem, FolderKind, McpConnects, Mutation as M, SetId,
    ToolChoice,
};

pub fn capabilities(repeated: &mut Repeated) {
    let mut w = workspace();
    apply(&mut w, M::CreateCapabilities { id: None }).unwrap();
    let new_skill = |name: &str| M::NewSkill {
        name: name.into(),
        description: "What it does".into(),
        by_name: false,
        id: None,
    };
    let Created::Page(skill) = created(&mut w, new_skill("review")) else {
        panic!("a skill")
    };
    let server = M::NewMcpServer {
        name: "files".into(),
        connects: McpConnects::Command,
        id: None,
    };
    let Created::Code(server) = created(&mut w, server) else {
        panic!("an MCP server")
    };
    let set = SetId::new().unwrap();
    let new_set = |id: &SetId, name: &str| M::CreateSet {
        name: name.into(),
        id: id.clone(),
    };
    apply(&mut w, new_set(&set, "Work")).unwrap();
    let on = M::SwitchSetEntry {
        set: set.clone(),
        entry: CapabilityRef::Code(server.clone()),
        on: true,
    };
    apply(&mut w, on).unwrap();
    let cli = CliId::new().unwrap();
    let new_cli = |id: &CliId, name: &str| M::NewCli {
        name: name.into(),
        command: name.into(),
        description: String::new(),
        id: id.clone(),
    };
    apply(&mut w, new_cli(&cli, "gh")).unwrap();
    let new_folder = |name: &str| M::NewFolder {
        kind: FolderKind::Skill,
        name: name.into(),
    };
    let Created::Folder(folder) = created(&mut w, new_folder("Reviews")) else {
        panic!("a folder")
    };
    let turns: Vec<(&str, Turn)> = vec![
        ("the same skill renamed", {
            Box::new(|at, _| M::RenameCapability {
                item: CapabilityRef::Page(skill.clone()),
                name: format!("review-{at}"),
            })
        }),
        ("the same skill described", {
            Box::new(|at, _| M::SetSkillDescription {
                skill: skill.clone(),
                description: format!("What it does {at}"),
            })
        }),
        ("the same skill by name and not", {
            Box::new(|at, _| M::SetSkillByName {
                skill: skill.clone(),
                by_name: at.is_multiple_of(2),
            })
        }),
        ("the same setup of a server", {
            Box::new(|at, _| M::SetCodeText {
                code: server.clone(),
                text: format!("{{\"command\": \"files-{at}\"}}"),
            })
        }),
        ("the same version skipped", {
            Box::new(|at, _| M::SkipVersion {
                server: server.clone(),
                version: format!("1.{at}"),
            })
        }),
        ("the same set renamed", {
            Box::new(|at, _| M::RenameSet {
                set: set.clone(),
                name: format!("Work {at}"),
            })
        }),
        ("the same skill of a set on and off", {
            Box::new(|at, _| M::SwitchSetEntry {
                set: set.clone(),
                entry: CapabilityRef::Page(skill.clone()),
                on: at.is_multiple_of(2),
            })
        }),
        ("the same tools of a set", {
            Box::new(|at, _| M::SetTools {
                set: set.clone(),
                server: server.clone(),
                tools: one_of(at, [ToolChoice::ReadOnly, ToolChoice::All]),
            })
        }),
        ("the same default set", {
            Box::new(|at, _| M::SetDefaultSet {
                set: one_of(at, [Some(set.clone()), None]),
            })
        }),
        ("the same CLI", {
            Box::new(|at, _| M::EditCli {
                cli: cli.clone(),
                name: "gh".into(),
                command: "gh".into(),
                description: format!("Talks to it {at}"),
            })
        }),
        ("the same folder renamed", {
            Box::new(|at, _| M::RenameFolder {
                folder: folder.clone(),
                name: format!("Reviews {at}"),
            })
        }),
        ("the same skill in a folder and not", {
            Box::new(|at, _| M::MoveToFolder {
                item: FolderItem::Skill(skill.clone()),
                folder: one_of(at, [Some(folder.clone()), None]),
            })
        }),
        ("a folder made and deleted", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Folder(folder))) => M::DeleteFolder {
                    folder: folder.clone(),
                },
                _ => new_folder("Later"),
            })
        }),
        ("a set made and deleted", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Set(set))) => M::DeleteSet { set: set.clone() },
                _ => new_set(&SetId::new().unwrap(), "Later"),
            })
        }),
        ("a CLI made and deleted", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Cli(cli))) => M::DeleteCli { cli: cli.clone() },
                _ => new_cli(&CliId::new().unwrap(), "later"),
            })
        }),
        ("a skill made and deleted", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Page(skill))) => M::DeleteCapability {
                    item: CapabilityRef::Page(skill.clone()),
                },
                _ => new_skill("later"),
            })
        }),
    ];
    repeated.all(w, turns);
}
