use serde_json::{Value, json};

use super::*;

fn read_again(workspace: &mut Workspace<Flaky>, read: impl Fn(&mut Workspace<Flaky>)) -> usize {
    workspace.store.chunk_reads = 0;
    read(workspace);
    workspace.store.chunk_reads
}

fn agent(workspace: &mut Workspace<Flaky>, role: RoleId) -> Actor {
    let profile = AgentProfileId::new("scribe");
    let allow = Mutation::AllowAgentGrant {
        host: "desk".into(),
        thread: "t".into(),
        profile: profile.clone(),
        role,
        area: None,
        expires: None,
    };
    apply(workspace, allow).unwrap();
    workspace
        .agent_actor("desk", "t", Some(&profile), &mut Vec::new())
        .unwrap()
}

fn role(workspace: &mut Workspace<Flaky>, targets: Vec<Target>) -> RoleId {
    let allows = Allows {
        read: true,
        ..Allows::default()
    };
    let setup = RoleSetup {
        name: "Narrow".into(),
        grants: targets
            .into_iter()
            .map(|target| Grant { target, allows })
            .collect(),
        sensitive: Vec::new(),
    };
    let Created::Role(role) = created(workspace, Mutation::CreateRole { setup }) else {
        panic!("a Role")
    };
    role
}

fn page_in(workspace: &mut Workspace<Flaky>, area: &AreaId, title: &str) -> PageId {
    let create = Mutation::CreatePage {
        id: None,
        area: area.clone(),
        parent: None,
        title: title.into(),
    };
    let Created::Page(page) = created(workspace, create) else {
        panic!("a Page")
    };
    page
}

fn table_on(workspace: &mut Workspace<Flaky>, page: &PageId, name: &str) -> BlockId {
    let add = Mutation::AddDatabaseBlock {
        id: None,
        page: page.clone(),
        after: None,
        name: name.into(),
        layout: Layout::Table,
    };
    let Created::Block { block, .. } = created(workspace, add) else {
        panic!("a Table")
    };
    block
}

fn reads(
    workspace: &mut Workspace<Flaky>,
    actor: &Actor,
    command: &str,
    args: Value,
) -> (usize, Value) {
    workspace.docs.clear();
    workspace.store.chunk_reads = 0;
    let (answer, _) = workspace.cli(actor.clone(), command, args).unwrap();
    (workspace.store.chunk_reads, answer)
}

#[test]
fn describing_a_table_reads_only_the_pages_that_show_it() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let table = table_on(&mut workspace, &page, "Costs");
    let other = page_in(&mut workspace, &area, "Porto");
    let show = Mutation::AddTableView {
        page: other.clone(),
        after: None,
        table: table.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    created(&mut workspace, show);
    for at in 0..20 {
        page_in(&mut workspace, &area, &format!("Notes {at}"));
    }
    let scribe = agent(&mut workspace, Template::CanView.id());
    let named = json!({"table": table.to_string()});
    let (read, answer) = reads(&mut workspace, &scribe, "table read", named.clone());
    let views = answer["views"].as_array().unwrap();
    assert_eq!(views.len(), 2);
    for page in [&page, &other] {
        let shows = |view: &Value| view["page"] == json!(page.to_string());
        assert!(views.iter().any(shows));
    }
    assert_eq!(read, 5);

    let only = role(
        &mut workspace,
        vec![Target::Table(table.clone()), Target::Page(page.clone())],
    );
    apply(&mut workspace, Mutation::DeletePage { page }).unwrap();
    let (_, answer) = reads(&mut workspace, &scribe, "table read", named.clone());
    assert_eq!(answer["views"].as_array().unwrap().len(), 1);
    let narrow = agent(&mut workspace, only.clone());
    apply(
        &mut workspace,
        Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role: only,
        },
    )
    .unwrap();
    let (_, answer) = reads(&mut workspace, &narrow, "table read", named);
    assert_eq!(answer["views"], json!([]));
}

#[test]
fn reading_a_page_by_its_id_reads_neither_other_areas_nor_tables() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let (secret, hidden) = new_page(&mut workspace);
    for _ in 0..10 {
        let (_, page) = new_page(&mut workspace);
        table_on(&mut workspace, &page, "Costs");
    }
    let deleted = page_in(&mut workspace, &secret, "Gone");
    let remove = Mutation::DeletePage {
        page: deleted.clone(),
    };
    apply(&mut workspace, remove).unwrap();
    let scribe = agent(&mut workspace, Template::CanManage.id());
    let read = |workspace: &mut Workspace<Flaky>, page: &PageId| {
        let named = json!({"page": page.to_string()});
        let (read, answer) = reads(workspace, &scribe, "page read", named);
        assert_eq!(answer["page"], json!(page.to_string()));
        read
    };
    assert_eq!(read(&mut workspace, &page), 3);
    assert_eq!(read(&mut workspace, &hidden), 4);

    let narrow = role(&mut workspace, vec![Target::Area(area.clone())]);
    let set = Mutation::SetAgentRole {
        agent: AgentProfileId::new("scribe"),
        role: narrow,
    };
    apply(&mut workspace, set).unwrap();
    assert_eq!(read(&mut workspace, &page), 3);
    let unknown = PageId::new().unwrap();
    let refusals = [&hidden, &deleted, &unknown].map(|page| {
        let args = json!({"page": page.to_string()});
        let failure = workspace
            .cli(scribe.clone(), "page read", args)
            .unwrap_err();
        let message = failure.error.replace(page.as_str(), "it");
        (failure.code, message)
    });
    assert_eq!(refusals[0].0, "not_found");
    assert_eq!(refusals[0], refusals[1]);
    assert_eq!(refusals[0], refusals[2]);
    let under = [&hidden, &deleted, &unknown].map(|page| {
        let args = json!({"title": "New", "under": page.to_string()});
        let failure = workspace.cli(scribe.clone(), "page new", args).unwrap_err();
        (failure.code, failure.error.replace(page.as_str(), "it"))
    });
    assert_eq!(under[0], under[1]);
    assert_eq!(under[0], under[2]);
}

#[test]
fn listing_pages_asks_for_each_right_as_reading_one_page_does() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let mut areas = Vec::new();
    let mut pages = Vec::new();
    for _ in 0..3 {
        let (area, page) = new_page(&mut workspace);
        for title in ["Lisbon", "Porto"] {
            pages.push(page_in(&mut workspace, &area, title));
        }
        pages.push(page);
        areas.push(area);
    }
    for page in [&pages[0], &pages[4]] {
        let protect = Mutation::ProtectPage {
            page: page.clone(),
            roles: Vec::new(),
        };
        apply(&mut workspace, protect).unwrap();
    }
    let grants = [
        vec![Target::Workspace],
        vec![Target::Area(areas[1].clone())],
        vec![
            Target::Area(areas[0].clone()),
            Target::Page(pages[4].clone()),
        ],
        vec![
            Target::Page(pages[0].clone()),
            Target::Page(pages[7].clone()),
        ],
        Vec::new(),
    ];
    let mut roles: Vec<RoleId> = grants
        .into_iter()
        .map(|targets| role(&mut workspace, targets))
        .collect();
    roles.push(Template::CanManage.id());
    let mut permissions: Vec<Permission> = roles.iter().cloned().map(Permission::Role).collect();
    permissions.push(Permission::Owner);
    for role in &roles {
        for grant_role in &roles {
            for area in [None, Some(areas[1].clone())] {
                permissions.push(Permission::Agent {
                    role: role.clone(),
                    grant_role: grant_role.clone(),
                    area,
                });
            }
        }
    }
    for permission in permissions {
        for area in &areas {
            let reads = workspace.reads_pages(&permission, area).unwrap();
            for page in workspace.pages(area).unwrap() {
                let scope = crate::role::Scope::Page(page.id.clone());
                let one = workspace.permission_allows(&permission, &scope).unwrap();
                assert_eq!(reads(&page), one.read, "{permission:?} {}", page.title);
            }
        }
    }
}
