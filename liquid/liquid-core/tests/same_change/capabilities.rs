use super::*;
use liquid_core::{CliId, SetId};
use serde_json::json;

pub fn capabilities(repeated: &mut Repeated) {
    let mut w = workspace();
    apply(&mut w, M::CreateCapabilities { id: None }).unwrap();
    let new_skill = |name: &str| {
        let skill = json!({ "name": name, "description": "What it does", "by_name": false });
        change("NewSkill", skill)
    };
    let Created::Page(skill) = created(&mut w, new_skill("review")) else {
        panic!("a skill")
    };
    let server = json!({ "name": "files", "connects": "Command" });
    let server = made(&mut w, "NewMcpServer", server);
    let new_set = |id: &SetId, name: &str| change("CreateSet", json!({ "name": name, "id": id }));
    let set = SetId::new().unwrap();
    apply(&mut w, new_set(&set, "Work")).unwrap();
    let switch = |entry: serde_json::Value, on: bool| {
        change(
            "SwitchSetEntry",
            json!({ "set": set, "entry": entry, "on": on }),
        )
    };
    apply(&mut w, switch(json!({ "Code": server }), true)).unwrap();
    let new_cli = |id: &CliId, name: &str| {
        let cli = json!({ "name": name, "command": name, "description": "", "id": id });
        change("NewCli", cli)
    };
    let cli = CliId::new().unwrap();
    apply(&mut w, new_cli(&cli, "gh")).unwrap();
    let new_folder = |name: &str| change("NewFolder", json!({ "kind": "Skill", "name": name }));
    let Created::Folder(folder) = created(&mut w, new_folder("Reviews")) else {
        panic!("a folder")
    };
    let turns = vec![
        same("the same skill renamed", |at| {
            let name = format!("review-{at}");
            change(
                "RenameCapability",
                json!({ "item": { "Page": skill }, "name": name }),
            )
        }),
        same("the same skill described", |at| {
            let description = format!("What it does {at}");
            change(
                "SetSkillDescription",
                json!({ "skill": skill, "description": description }),
            )
        }),
        same("the same skill by name and not", |at| {
            change(
                "SetSkillByName",
                json!({ "skill": skill, "by_name": at.is_multiple_of(2) }),
            )
        }),
        same("the same setup of a server", |at| {
            let text = format!("{{\"command\": \"files-{at}\"}}");
            change("SetCodeText", json!({ "code": server, "text": text }))
        }),
        same("the same version skipped", |at| {
            change(
                "SkipVersion",
                json!({ "server": server, "version": format!("1.{at}") }),
            )
        }),
        same("the same set renamed", |at| {
            change(
                "RenameSet",
                json!({ "set": set, "name": format!("Work {at}") }),
            )
        }),
        same("the same skill of a set on and off", |at| {
            switch(json!({ "Page": skill }), at.is_multiple_of(2))
        }),
        same("the same tools of a set", |at| {
            let tools = one_of(at, ["read_only", "all"]);
            change(
                "SetTools",
                json!({ "set": set, "server": server, "tools": tools }),
            )
        }),
        same("the same default set", |at| {
            change(
                "SetDefaultSet",
                json!({ "set": one_of(at, [Some(&set), None]) }),
            )
        }),
        same("the same CLI", |at| {
            let talks = format!("Talks to it {at}");
            let gh = json!({ "cli": cli, "name": "gh", "command": "gh", "description": talks });
            change("EditCli", gh)
        }),
        same("the same folder renamed", |at| {
            change(
                "RenameFolder",
                json!({ "folder": folder, "name": format!("Reviews {at}") }),
            )
        }),
        same("the same skill in a folder and not", |at| {
            let folder = one_of(at, [Some(&folder), None]);
            change(
                "MoveToFolder",
                json!({ "item": { "Skill": skill }, "folder": folder }),
            )
        }),
        pair(
            "a folder made and deleted",
            || new_folder("Later"),
            |folder| change("DeleteFolder", json!({ "folder": folder })),
        ),
        pair(
            "a set made and deleted",
            || new_set(&SetId::new().unwrap(), "Later"),
            |set| change("DeleteSet", json!({ "set": set })),
        ),
        pair(
            "a CLI made and deleted",
            || new_cli(&CliId::new().unwrap(), "later"),
            |cli| change("DeleteCli", json!({ "cli": cli })),
        ),
        pair(
            "a skill made and deleted",
            || new_skill("later"),
            |skill| change("DeleteCapability", json!({ "item": { "Page": skill } })),
        ),
    ];
    repeated.all(w, turns);
}
