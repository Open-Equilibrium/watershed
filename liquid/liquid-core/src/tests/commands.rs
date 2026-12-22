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
