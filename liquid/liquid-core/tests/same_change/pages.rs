use super::*;
use liquid_core::{
    AgentProfileId, AutomationSetup, AutomationStep, Copied, Created, Mutation as M, Place,
    Repository, RoleSetup, SourceKind, SourceList, SourceTabSetup, Step, Template, Trigger,
};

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
    let narrow = |name: &str| RoleSetup {
        name: name.into(),
        grants: Vec::new(),
        sensitive: Vec::new(),
    };
    let role = common::role(&mut w, Vec::new(), Vec::new());
    let agent = AgentProfileId::new("scribe");
    let hello = |name: String| AutomationSetup {
        name,
        trigger: Some(Trigger::RowAdded(table.clone())),
        conditions: Vec::new(),
        steps: vec![AutomationStep {
            act: Step::Notify {
                message: "Hello".into(),
            },
            only_if: Vec::new(),
        }],
        outside: false,
    };
    let make = M::CreateAutomation {
        setup: Box::new(hello("Greet".into())),
    };
    let Created::Automation(automation) = created(&mut w, make) else {
        panic!("an Automation")
    };
    let repositories = M::AddRepositories {
        area: area.clone(),
        parent: None,
        repositories: ["one", "two"].map(repository).to_vec(),
    };
    let Created::Sources(sources) = created(&mut w, repositories) else {
        panic!("Sources")
    };
    let source = &sources[0];
    let tabs = ["Mine", "Yours"].map(|name| {
        let add = M::AddSourceTab {
            source: source.clone(),
            after: None,
            list: SourceList::Issues,
            name: name.into(),
            setup: SourceTabSetup::default(),
        };
        let Created::SourceTab(tab) = created(&mut w, add) else {
            panic!("a tab")
        };
        tab
    });
    let file = M::AddSource {
        area: area.clone(),
        parent: None,
        name: "Ledger".into(),
        kind: SourceKind::File,
    };
    let Created::Source(file) = created(&mut w, file) else {
        panic!("a Source")
    };
    let given = w.templates().unwrap()[0].id.clone();
    let save = M::DuplicatePage {
        id: None,
        page: common::page(&mut w, &area, "Ticket"),
        template: true,
        with: Copied::default(),
    };
    let Created::Page(template) = created(&mut w, save) else {
        panic!("a template")
    };
    let turns: Vec<(&str, Turn)> = vec![
        ("the same Workspace renamed", {
            Box::new(|at, _| M::RenameWorkspace {
                name: format!("Work {at}"),
            })
        }),
        ("the same icon of the Workspace", {
            Box::new(|at, _| M::SetWorkspaceIcon {
                icon: one_of(at, ["a", "b"]).into(),
            })
        }),
        ("the same Area renamed", {
            Box::new(|at, _| M::RenameArea {
                area: area.clone(),
                name: format!("Area {at}"),
            })
        }),
        ("the same Page renamed", {
            Box::new(|at, _| M::RenamePage {
                page: page.clone(),
                title: format!("Main {at}"),
            })
        }),
        ("the same icon of a Page", {
            Box::new(|at, _| M::SetPageIcon {
                page: page.clone(),
                icon: one_of(at, ["a", "b"]).into(),
            })
        }),
        ("the same Page moved", {
            Box::new(|at, _| M::MovePage {
                page: other.clone(),
                parent: one_of(at, [Some(page.clone()), None]),
                place: Place::Last,
            })
        }),
        ("a Page made and deleted", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Page(page))) => M::DeletePage { page: page.clone() },
                _ => M::CreatePage {
                    area: area.clone(),
                    parent: None,
                    title: "Later".into(),
                    id: None,
                    table: None,
                },
            })
        }),
        ("the same Page protected and not", {
            Box::new(|at, _| match at % 2 {
                0 => M::ProtectPage {
                    page: page.clone(),
                    roles: vec![Template::CanEdit.id()],
                },
                _ => M::UnprotectPage { page: page.clone() },
            })
        }),
        ("the same comment edited", {
            Box::new(|at, _| M::EditComment {
                page: page.clone(),
                comment: comment.clone(),
                text: format!("Look {at}"),
            })
        }),
        ("the same comment resolved and not", {
            Box::new(|at, _| M::ResolveComment {
                page: page.clone(),
                comment: comment.clone(),
                resolved: at.is_multiple_of(2),
            })
        }),
        ("a comment added and deleted", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Comment(comment))) => M::DeleteComment {
                    page: page.clone(),
                    comment: comment.clone(),
                },
                _ => comment_on(&page),
            })
        }),
        ("the same Role", {
            Box::new(|at, _| M::SetRole {
                role: role.clone(),
                setup: narrow(&format!("Narrow {at}")),
            })
        }),
        ("the same Role of an agent", {
            Box::new(|at, _| M::SetAgentRole {
                agent: agent.clone(),
                role: one_of(at, [role.clone(), Template::CanEdit.id()]),
            })
        }),
        ("a Role made and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Role(role))) => M::RemoveRole { role: role.clone() },
                _ => M::CreateRole {
                    setup: narrow("Later"),
                },
            })
        }),
        ("the same agent allowed and not", {
            Box::new(|at, _| match at % 2 {
                0 => M::AllowAgentGrant {
                    host: "desk".into(),
                    thread: "t".into(),
                    profile: agent.clone(),
                    role: Template::CanEdit.id(),
                    area: None,
                    expires: None,
                },
                _ => M::RevokeAgentGrant {
                    host: "desk".into(),
                    thread: "t".into(),
                },
            })
        }),
        ("the same Automation", {
            Box::new(|at, _| M::SetAutomation {
                automation: automation.clone(),
                setup: Box::new(hello(format!("Greet {at}"))),
            })
        }),
        ("the same Role of an Automation", {
            Box::new(|at, _| M::SetAutomationRole {
                automation: automation.clone(),
                role: one_of(at, [Template::CanEdit.id(), Template::CanView.id()]),
            })
        }),
        ("an Automation made and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Automation(automation))) => M::RemoveAutomation {
                    automation: automation.clone(),
                },
                _ => M::CreateAutomation {
                    setup: Box::new(hello("Later".into())),
                },
            })
        }),
        ("the same Source renamed", {
            Box::new(|at, _| M::RenameSource {
                source: file.clone(),
                name: format!("Source {at}"),
            })
        }),
        ("the same Source moved", {
            Box::new(|at, _| M::MoveSource {
                source: source.clone(),
                parent: one_of(at, [Some(page.clone()), None]),
                place: Place::Last,
            })
        }),
        ("the same Source protected and not", {
            Box::new(|at, _| match at % 2 {
                0 => M::ProtectSource {
                    source: source.clone(),
                    roles: vec![Template::CanEdit.id()],
                },
                _ => M::UnprotectSource {
                    source: source.clone(),
                },
            })
        }),
        ("the same repository of a Source", {
            Box::new(|at, _| M::ChangeRepository {
                source: source.clone(),
                repository: repository(one_of(at, ["three", "one"])),
            })
        }),
        ("a tab of a Source added and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::SourceTab(tab))) => M::RemoveSourceTab {
                    source: source.clone(),
                    tab: tab.clone(),
                },
                _ => M::AddSourceTab {
                    source: source.clone(),
                    after: None,
                    list: SourceList::Issues,
                    name: "Mine".into(),
                    setup: SourceTabSetup::default(),
                },
            })
        }),
        ("the same Automation on and off", {
            Box::new(|at, _| M::SetAutomationOn {
                automation: automation.clone(),
                on: at.is_multiple_of(2),
            })
        }),
        ("the same tab of a Source", {
            Box::new(|at, _| M::UpdateSourceTab {
                source: source.clone(),
                tab: tabs[0].clone(),
                name: format!("Mine {at}"),
                setup: SourceTabSetup::default(),
            })
        }),
        ("the same tab of a Source moved", {
            Box::new(|at, _| M::MoveSourceTab {
                source: source.clone(),
                tab: tabs[0].clone(),
                place: one_of(at, [Place::Last, Place::First]),
            })
        }),
        ("the same agent asking and denied", {
            Box::new(|at, _| match at % 2 {
                0 => M::RequestAgentGrant {
                    host: "desk".into(),
                    thread: "u".into(),
                    profile: agent.clone(),
                },
                _ => M::DenyAgentGrant {
                    host: "desk".into(),
                    thread: "u".into(),
                },
            })
        }),
        ("the same template removed and not", {
            Box::new(|at, _| M::SetTemplateRemoved {
                template: given.clone(),
                removed: at.is_multiple_of(2),
            })
        }),
        ("the same template of the Pages of a Table", {
            Box::new(|at, _| M::SetPageTemplate {
                block: table.clone(),
                template: one_of(at, [Some(template.clone()), None]),
            })
        }),
    ];
    repeated.all(w, turns);
}

fn repository(name: &str) -> Repository {
    Repository {
        owner: "example".into(),
        name: name.into(),
    }
}
