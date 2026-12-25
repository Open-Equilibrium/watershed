use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::clock::fixed;

fn read_again(workspace: &mut Workspace<Flaky>, read: impl Fn(&mut Workspace<Flaky>)) -> usize {
    workspace.store.chunk_reads = 0;
    read(workspace);
    workspace.store.chunk_reads
}

pub(super) fn agent(workspace: &mut Workspace<Flaky>, role: RoleId) -> Actor {
    agent_in(workspace, "t", role)
}

pub(super) fn agent_in(workspace: &mut Workspace<Flaky>, thread: &str, role: RoleId) -> Actor {
    let profile = AgentProfileId::new("scribe");
    let allow = Mutation::AllowAgentGrant {
        host: "desk".into(),
        thread: thread.into(),
        profile: profile.clone(),
        role,
        area: None,
        expires: None,
    };
    apply(workspace, allow).unwrap();
    workspace
        .agent_actor("desk", thread, Some(&profile), &mut Vec::new())
        .unwrap()
}

pub(super) fn role(workspace: &mut Workspace<Flaky>, targets: Vec<Target>) -> RoleId {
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

pub(super) fn page_in(workspace: &mut Workspace<Flaky>, area: &AreaId, title: &str) -> PageId {
    let create = Mutation::CreatePage {
        table: None,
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

pub(super) fn table_on(workspace: &mut Workspace<Flaky>, page: &PageId, name: &str) -> BlockId {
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
fn describing_a_table_asks_once_for_the_rights_to_a_page_that_shows_it_often() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (_, hidden) = new_page(&mut workspace);
    let table = table_on(&mut workspace, &page, "Costs");
    let only = role(&mut workspace, vec![Target::Table(table.clone())]);
    let scribe = agent(&mut workspace, only);
    let asked = |workspace: &mut Workspace<Flaky>| {
        let views = workspace.table_views(&table).unwrap().len();
        let before = workspace.uses;
        workspace.table_views(&table).unwrap();
        let listing = workspace.uses - before;
        let before = workspace.uses;
        let named = json!({"table": table.to_string()});
        let (answer, _) = workspace.cli(scribe.clone(), "table read", named).unwrap();
        assert_eq!(answer["views"], json!([]));
        (views, workspace.uses - before - listing)
    };
    let show = |workspace: &mut Workspace<Flaky>| {
        let show = Mutation::AddTableView {
            page: hidden.clone(),
            after: None,
            table: table.clone(),
            title: String::new(),
            tabs: Vec::new(),
        };
        created(workspace, show);
    };
    show(&mut workspace);
    let (_, once) = asked(&mut workspace);
    for _ in 0..30 {
        show(&mut workspace);
    }
    assert_eq!(asked(&mut workspace), (32, once));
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

#[test]
fn a_command_finds_the_table_of_the_command_before_it_still_loaded() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let table = table_on(&mut workspace, &page, "Costs");
    let scribe = agent(&mut workspace, Template::CanEdit.id());
    let add = |workspace: &mut Workspace<Flaky>| {
        workspace.rest_unkept(|_| false);
        read_again(workspace, |workspace| {
            let named = json!({"table": table.to_string()});
            workspace.cli(scribe.clone(), "row add", named).unwrap();
        })
    };
    assert_eq!(add(&mut workspace), 0);
    assert_eq!(add(&mut workspace), 0);
    let now = 1_800_000_000;
    fixed::set(now);
    workspace.set_resting_bytes(0);
    assert_eq!(add(&mut workspace), 0);
    workspace.rest_unkept(|_| false);
    fixed::set(now + 60);
    assert_eq!(add(&mut workspace), 1);
}

#[test]
fn the_table_used_last_stays_above_the_limit_until_nothing_reads_it_for_a_minute() {
    let now = 1_800_000_000;
    fixed::set(now);
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let [costs, bills] = ["Costs", "Bills"].map(|name| table_on(&mut workspace, &page, name));
    workspace.set_resting_bytes(0);
    let nothing = |_: &Document| false;
    let mut rest = |used: &[&BlockId], at: i64, kept: &dyn Fn(&Document) -> bool| {
        fixed::set(now + at);
        for table in used {
            workspace.database(table).unwrap();
        }
        workspace.views(&page, 0, 1).unwrap();
        workspace.rest_unkept(kept);
        assert!(!workspace.is_loaded(&page), "a Page is read again soon");
        let loaded = [&costs, &bills].map(|table| workspace.is_table_loaded(table));
        let left = workspace.last_table_leaves_in();
        (loaded, left.map(|left| left.as_secs()))
    };
    assert_eq!(
        rest(&[&bills, &costs], 0, &nothing),
        ([true, false], Some(60))
    );
    assert_eq!(rest(&[], 59, &nothing), ([true, false], Some(1)));
    assert_eq!(rest(&[&costs], 59, &nothing), ([true, false], Some(60)));
    assert_eq!(rest(&[&bills], 100, &nothing), ([false, true], Some(60)));
    assert_eq!(rest(&[], 160, &nothing), ([false, false], None));
    assert_eq!(rest(&[&costs], 200, &nothing), ([true, false], Some(60)));
    assert_eq!(rest(&[], 190, &nothing), ([true, false], Some(60)));
    let shown = Document::Table(costs.clone());
    let follows = |document: &Document| *document == shown;
    assert_eq!(rest(&[], 400, &follows), ([true, false], None));
}

#[test]
fn documents_rest_within_a_limit_that_counts_the_open_ones() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, open) = new_page(&mut workspace);
    let [first, second, third] = ["1", "2", "3"].map(|title| page_in(&mut workspace, &area, title));
    for page in [&open, &first, &second, &third] {
        add_text(&mut workspace, page, None, "Five days");
    }
    let read = |workspace: &mut Workspace<Flaky>, page: &PageId| {
        read_again(workspace, |workspace| {
            workspace.views(page, 0, 1).unwrap();
        })
    };
    let rest = |workspace: &mut Workspace<Flaky>| {
        workspace.rest_unkept(|document| *document == Document::Page(open.clone()));
    };
    workspace.retain_loaded(|document| *document == Document::Page(open.clone()));
    let open_only = workspace.loaded_bytes();
    read(&mut workspace, &first);
    let one = workspace.loaded_bytes() - open_only;
    assert!(one > 0);
    workspace.set_resting_bytes(open_only + 2 * one);
    for page in [&second, &first, &third] {
        read(&mut workspace, page);
        rest(&mut workspace);
        assert!(workspace.loaded_bytes() <= open_only + 2 * one);
    }
    assert!(!workspace.is_loaded(&second));
    assert_eq!(read(&mut workspace, &first), 0);
    assert_eq!(read(&mut workspace, &third), 0);
    workspace.set_resting_bytes(open_only);
    rest(&mut workspace);
    assert!(workspace.is_loaded(&open));
    assert!(!workspace.is_loaded(&first) && !workspace.is_loaded(&third));
}

#[test]
fn a_resting_document_counts_the_size_of_its_values() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let table = table_on(&mut workspace, &page, "Costs");
    let field = workspace.database(&table).unwrap().unwrap().fields[0].clone();
    let add = Mutation::AddWhiteboardBlock {
        id: None,
        page: page.clone(),
        after: None,
    };
    let Created::Block { block, view, .. } = created(&mut workspace, add) else {
        panic!("a Whiteboard")
    };
    let strokes = |at: usize| stroke(0, crate::MAX_POINTS, |point| [point as f32, at as f32, 0.5]);
    let draw = Mutation::EditDrawing {
        page: page.clone(),
        block,
        add: (0..90).map(strokes).collect(),
        change: vec![],
        remove: vec![],
    };
    let rename = Mutation::RenameView {
        page: page.clone(),
        view,
        title: "x".repeat(500_000),
    };
    let row = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: vec![(field.id, crate::Cell::Text("x".repeat(500_000)))],
    };
    let shown = |workspace: &mut Workspace<Flaky>| {
        workspace.views(&page, 0, 9).unwrap();
        workspace.database(&table).unwrap();
        workspace.loaded_bytes()
    };
    for (change, values) in [
        (draw, 90 * crate::MAX_POINTS * 12),
        (rename, 500_000),
        (row, 500_000),
    ] {
        let before = shown(&mut workspace);
        apply(&mut workspace, change).unwrap();
        assert!(shown(&mut workspace) >= before + values);
        workspace.retain_loaded(|_| false);
        assert!(shown(&mut workspace) >= before + values);
    }
    workspace.set_resting_bytes(1_000_000);
    workspace.set_last_table_stays(Duration::ZERO);
    workspace.rest_unkept(|_| false);
    assert!(workspace.loaded_bytes() <= 1_000_000);
}

#[test]
fn a_resting_document_answers_with_the_rights_and_the_content_of_now() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    add_text(&mut workspace, &page, None, "Five days");
    let table = table_on(&mut workspace, &page, "Costs");
    let scribe = agent(&mut workspace, Template::CanEdit.id());
    let ask = |workspace: &mut Workspace<Flaky>, command: &str, args: Value| {
        let answer = workspace.cli(scribe.clone(), command, args);
        workspace.rest_unkept(|_| false);
        answer
            .map(|(answer, _)| answer)
            .map_err(|failure| failure.code)
    };
    let of_page = json!({"page": page.to_string()});
    let of_table = json!({"table": table.to_string()});
    let text = ask(&mut workspace, "page read", of_page.clone()).unwrap()["markdown"].clone();
    assert!(text.as_str().unwrap().contains("Five days"));
    ask(&mut workspace, "row add", of_table.clone()).unwrap();
    assert!(workspace.is_loaded(&page) && workspace.is_table_loaded(&table));

    let protect = Mutation::ProtectTable {
        table: table.clone(),
        roles: Vec::new(),
    };
    apply(&mut workspace, protect).unwrap();
    let added = ask(&mut workspace, "row add", of_table.clone());
    assert_eq!(added.unwrap_err(), "denied");
    ask(&mut workspace, "table rows", of_table.clone()).unwrap();

    let nothing = role(&mut workspace, Vec::new());
    let withdraw = Mutation::SetAgentRole {
        agent: AgentProfileId::new("scribe"),
        role: nothing,
    };
    apply(&mut workspace, withdraw).unwrap();
    for (command, args) in [
        ("page read", &of_page),
        ("table rows", &of_table),
        ("table read", &of_table),
    ] {
        let refused = ask(&mut workspace, command, args.clone());
        assert_eq!(refused.unwrap_err(), "not_found", "{command}");
    }

    let owner = Actor::Person(PersonId::new("benni"));
    apply(&mut workspace, Mutation::DeletePage { page: page.clone() }).unwrap();
    workspace.rest_unkept(|_| false);
    workspace.purge(&owner, &Purge::Page(page.clone())).unwrap();
    workspace.rest_unkept(|_| false);
    let resting = workspace.views(&page, 0, 9);
    workspace.docs.clear();
    assert_eq!(resting, workspace.views(&page, 0, 9));
    let deleted = Mutation::DeleteTable {
        block: table.clone(),
    };
    apply(&mut workspace, deleted).unwrap();
    workspace.rest_unkept(|_| false);
    workspace
        .purge(&owner, &Purge::Table(table.clone()))
        .unwrap();
    assert_eq!(
        workspace.rows(&table, &row_query()).unwrap_err(),
        Error::NotFound
    );

    let kept = page_in(&mut workspace, &area, "Porto");
    workspace.views(&kept, 0, 1).unwrap();
    workspace.rest_unkept(|_| false);
    let closed = Flaky {
        unreadable: Some(Document::Page(kept.clone())),
        ..Flaky::default()
    };
    workspace.replace_store(closed);
    assert!(workspace.views(&kept, 0, 1).is_err());
}

#[test]
fn a_table_nothing_read_for_a_minute_makes_room_like_any_other_document() {
    let now = 1_800_000_000;
    fixed::set(now);
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let table = table_on(&mut workspace, &page, "Costs");
    let newer = page_in(&mut workspace, &area, "Porto");
    let nothing = |_: &Document| false;
    workspace.retain_loaded(nothing);
    workspace.database(&table).unwrap();
    workspace.rest_unkept(nothing);
    let with_table = workspace.loaded_bytes();
    fixed::set(now + 60);
    workspace.views(&newer, 0, 1).unwrap();
    workspace.set_resting_bytes(with_table);
    workspace.rest_unkept(nothing);
    assert!(workspace.is_loaded(&newer) && !workspace.is_table_loaded(&table));
    assert_eq!(workspace.last_table_leaves_in(), None);
}
