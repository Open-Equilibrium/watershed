use super::*;
use liquid_core::Template;
use serde_json::{Value, json};

pub fn pages(repeated: &mut Repeated) {
    let Things {
        mut w,
        area,
        page,
        other,
        comment,
        table,
        ..
    } = Things::new();
    let (edits, views) = (Template::CanEdit.id(), Template::CanView.id());
    let narrow = |name: &str| json!({ "name": name, "grants": [], "sensitive": [] });
    let hello = |name: &str| {
        let notify = json!({ "Notify": { "message": "Hello" } });
        json!({ "name": name, "trigger": { "RowAdded": table }, "conditions": [], "steps": [notify] })
    };
    let repository = |name: &str| json!({ "owner": "example", "name": name });
    let role = common::role(&mut w, Vec::new(), Vec::new());
    let greet = json!({ "setup": hello("Greet") });
    let automation = made(&mut w, "CreateAutomation", greet);
    let two = ["one", "two"].map(repository);
    let added = json!({ "area": area, "repositories": two });
    let source = made(&mut w, "AddRepositories", added)[0].clone();
    let setup = json!({ "filters": [], "hidden": [], "order": [] });
    let source_tab = |name: &str| {
        let tab = json!({ "source": source, "list": "Issues", "name": name, "setup": setup });
        change("AddSourceTab", tab)
    };
    let tab = id_of!(SourceTab, created(&mut w, source_tab("Mine")));
    apply(&mut w, source_tab("Yours")).unwrap();
    let file = json!({ "area": area, "name": "Ledger", "kind": "File" });
    let file = made(&mut w, "AddSource", file);
    let given = w.templates().unwrap()[0].id.clone();
    let ticket = common::page(&mut w, &area, "Ticket");
    let save = json!({ "page": ticket, "template": true });
    let template = made(&mut w, "DuplicatePage", save);
    let grant = |kind: &str, thread: &str, more: Value| {
        change_of(kind, json!({ "host": "desk", "thread": thread }), more)
    };
    let turns = vec![
        same("the same Workspace renamed", |at| {
            change("RenameWorkspace", json!({ "name": format!("Work {at}") }))
        }),
        same("the same icon of the Workspace", |at| {
            change(
                "SetWorkspaceIcon",
                json!({ "icon": one_of(at, ["a", "b"]) }),
            )
        }),
        same("the same Area renamed", |at| {
            change(
                "RenameArea",
                json!({ "area": area, "name": format!("Area {at}") }),
            )
        }),
        same("the same Page renamed", |at| {
            change(
                "RenamePage",
                json!({ "page": page, "title": format!("Main {at}") }),
            )
        }),
        same("the same icon of a Page", |at| {
            change(
                "SetPageIcon",
                json!({ "page": page, "icon": one_of(at, ["a", "b"]) }),
            )
        }),
        same("the same Page language", |at| {
            change(
                "SetPageSpelling",
                json!({ "page": page, "language": one_of(at, ["en", "de"]) }),
            )
        }),
        same("the same Table moved", |at| {
            let parent = one_of(at, [Some(&page), None]);
            change(
                "MoveTable",
                json!({ "block": table, "parent": parent, "place": "Last" }),
            )
        }),
        same("the same Page moved", |at| {
            let parent = one_of(at, [Some(&page), None]);
            change(
                "MovePage",
                json!({ "page": other, "parent": parent, "place": "Last" }),
            )
        }),
        pair(
            "a Page made and deleted",
            || change("CreatePage", json!({ "area": area, "title": "Later" })),
            |page| change("DeletePage", json!({ "page": page })),
        ),
        pair(
            "the same Page protected and not",
            || change("ProtectPage", json!({ "page": page, "roles": [edits] })),
            |_| change("UnprotectPage", json!({ "page": page })),
        ),
        same("the same comment edited", |at| {
            let text = format!("Look {at}");
            change(
                "EditComment",
                json!({ "page": page, "comment": comment, "text": text }),
            )
        }),
        same("the same comment resolved and not", |at| {
            let resolved = at.is_multiple_of(2);
            change(
                "ResolveComment",
                json!({ "page": page, "comment": comment, "resolved": resolved }),
            )
        }),
        pair(
            "a comment added and deleted",
            || comment_on(&page),
            |comment| change("DeleteComment", json!({ "page": page, "comment": comment })),
        ),
        same("the same Role", |at| {
            change(
                "SetRole",
                json!({ "role": role, "setup": narrow(&format!("Narrow {at}")) }),
            )
        }),
        same("the same Role of an agent", |at| {
            change(
                "SetAgentRole",
                json!({ "agent": "scribe", "role": one_of(at, [&role, &edits]) }),
            )
        }),
        pair(
            "a Role made and removed",
            || change("CreateRole", json!({ "setup": narrow("Later") })),
            |role| change("RemoveRole", json!({ "role": role })),
        ),
        pair(
            "the same agent allowed and not",
            || {
                grant(
                    "AllowAgentGrant",
                    "t",
                    json!({ "profile": "scribe", "role": edits }),
                )
            },
            |_| grant("RevokeAgentGrant", "t", json!({})),
        ),
        same("the same Automation", |at| {
            let setup = hello(&format!("Greet {at}"));
            change(
                "SetAutomation",
                json!({ "automation": automation, "setup": setup }),
            )
        }),
        same("the same Role of an Automation", |at| {
            let role = one_of(at, [&edits, &views]);
            change(
                "SetAutomationRole",
                json!({ "automation": automation, "role": role }),
            )
        }),
        pair(
            "an Automation made and removed",
            || change("CreateAutomation", json!({ "setup": hello("Later") })),
            |automation| change("RemoveAutomation", json!({ "automation": automation })),
        ),
        same("the same Source renamed", |at| {
            change(
                "RenameSource",
                json!({ "source": file, "name": format!("Source {at}") }),
            )
        }),
        same("the same Source moved", |at| {
            let parent = one_of(at, [Some(&page), None]);
            change(
                "MoveSource",
                json!({ "source": source, "parent": parent, "place": "Last" }),
            )
        }),
        pair(
            "the same Source protected and not",
            || {
                change(
                    "ProtectSource",
                    json!({ "source": source, "roles": [edits] }),
                )
            },
            |_| change("UnprotectSource", json!({ "source": source })),
        ),
        same("the same repository of a Source", |at| {
            let to = repository(one_of(at, ["three", "one"]));
            change(
                "ChangeRepository",
                json!({ "source": source, "repository": to }),
            )
        }),
        pair(
            "a tab of a Source added and removed",
            || source_tab("Mine"),
            |tab| change("RemoveSourceTab", json!({ "source": source, "tab": tab })),
        ),
        same("the same Automation on and off", |at| {
            let on = at.is_multiple_of(2);
            change(
                "SetAutomationOn",
                json!({ "automation": automation, "on": on }),
            )
        }),
        same("the same tab of a Source", |at| {
            let name = format!("Mine {at}");
            change(
                "UpdateSourceTab",
                json!({ "source": source, "tab": tab, "name": name, "setup": setup }),
            )
        }),
        same("the same tab of a Source moved", |at| {
            let place = one_of(at, ["Last", "First"]);
            change(
                "MoveSourceTab",
                json!({ "source": source, "tab": tab, "place": place }),
            )
        }),
        pair(
            "the same agent asking and denied",
            || grant("RequestAgentGrant", "u", json!({ "profile": "scribe" })),
            |_| grant("DenyAgentGrant", "u", json!({})),
        ),
        same("the same template removed and not", |at| {
            let removed = at.is_multiple_of(2);
            change(
                "SetTemplateRemoved",
                json!({ "template": given, "removed": removed }),
            )
        }),
        same("the same template of the Pages of a Table", |at| {
            let template = one_of(at, [Some(&template), None]);
            change(
                "SetPageTemplate",
                json!({ "block": table, "template": template }),
            )
        }),
    ];
    repeated.all(w, turns);
}
