use std::slice::from_ref;

use super::{Flaky, add_text, apply, created, new_page, new_table, row_query};
use crate::{
    Actor, AgentProfileId, Allows, AreaId, Cell, ChartKind, ChartSetup, ChartSource, ChartValue,
    Created, Document, Error, FieldKind, Grant, Mutation, PageId, PersonId, Place, Purge,
    Repository, RoleSetup, SectionEdit, SourceKind, Store, Target, Template, Workspace,
};

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

fn unreadable<T>() -> Result<T, Error> {
    Err(Error::Storage("unreadable".into()))
}

fn work(w: &mut Workspace<Flaky>) -> AreaId {
    let name = "Work".into();
    let Created::Area(area) = created(w, Mutation::CreateArea { id: None, name }) else {
        panic!("an Area")
    };
    area
}

fn page_in(w: &mut Workspace<Flaky>, area: &AreaId, title: &str) -> PageId {
    let create = Mutation::CreatePage {
        table: None,
        id: None,
        area: area.clone(),
        parent: None,
        title: title.into(),
    };
    let Created::Page(page) = created(w, create) else {
        panic!("a Page")
    };
    page
}

fn without(w: Workspace<Flaky>, area: &AreaId) -> Workspace<Flaky> {
    let mut store = w.into_store();
    store.unreadable = Some(Document::Area(area.clone()));
    Workspace::open(store).unwrap()
}

fn shown(w: &mut Workspace<Flaky>, area: &AreaId) -> Vec<String> {
    let mut shown = Vec::new();
    for page in w.pages(area).unwrap() {
        shown.push(format!("{} {:?}", page.title, page.parent));
        for view in w.views(&page.id, 0, usize::MAX).unwrap() {
            let mut text = w.section(&page.id, &view.block).unwrap();
            let runs = text.iter_mut().flatten().flat_map(|line| &mut line.runs);
            for mark in runs.flat_map(|run| &mut run.marks) {
                if let crate::TextMark::Value { id, .. } = mark {
                    *id = None;
                }
            }
            shown.push(format!("{:?} {text:?}", view.kind));
        }
    }
    let sources = w.sources(area).unwrap().into_iter();
    shown.extend(sources.map(|source| source.name));
    for table in w.tables().unwrap() {
        let rows = w.rows(&table.id, &row_query()).unwrap().rows;
        let cells = rows.iter().map(|row| &row.cells).collect::<Vec<_>>();
        shown.push(format!("{} {cells:?}", table.name));
    }
    shown
}

fn repository(area: &AreaId) -> Mutation {
    Mutation::AddRepositories {
        area: area.clone(),
        parent: None,
        repositories: vec![Repository {
            owner: "liquid".into(),
            name: "tides".into(),
        }],
    }
}

fn many_steps(w: &mut Workspace<Flaky>, area: &AreaId) -> usize {
    let before = w.history(None, 1_000).unwrap().len();
    let page = page_in(w, area, "Plan");
    let (text, view) = add_text(w, &page, None, "Boats");
    let edit = Mutation::EditSection {
        page: page.clone(),
        block: text,
        edits: vec![SectionEdit::Value {
            at: 5,
            formula: "SUM(1, 2)".into(),
        }],
    };
    apply(w, edit).unwrap();
    let title = "Plans".into();
    apply(
        w,
        Mutation::RenamePage {
            page: page.clone(),
            title,
        },
    )
    .unwrap();
    let table = new_table(w, area, "Costs");
    let add = Mutation::AddTableView {
        page: page.clone(),
        after: Some(view.clone()),
        table: table.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    apply(w, add).unwrap();
    let field = Mutation::AddField {
        block: table.clone(),
        place: Place::Last,
        name: "Note".into(),
        kind: FieldKind::Text,
    };
    let Created::Field(field) = created(w, field) else {
        panic!("a field")
    };
    let row = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: vec![(field.clone(), Cell::Text("Sails".into()))],
    };
    let Created::Row(row) = created(w, row) else {
        panic!("a row")
    };
    let within = w.row_page(&table, &row).unwrap();
    add_text(w, &within, None, "Two of them");
    let set = Mutation::SetCell {
        block: table.clone(),
        row,
        field,
        value: Cell::Text("Ropes".into()),
    };
    apply(w, set).unwrap();
    apply(
        w,
        Mutation::RemoveView {
            page: page.clone(),
            view,
        },
    )
    .unwrap();
    let file = Mutation::AddSource {
        area: area.clone(),
        parent: Some(page.clone()),
        name: "Tides".into(),
        kind: SourceKind::File,
    };
    apply(w, file).unwrap();
    apply(w, Mutation::DeleteTable { block: table }).unwrap();
    apply(w, Mutation::DeletePage { page }).unwrap();
    let name = "More".into();
    apply(w, Mutation::CreateArea { id: None, name }).unwrap();
    w.history(None, 1_000).unwrap().len() - before
}

#[test]
fn undo_and_redo_work_beside_an_area_that_cannot_be_read() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (broken, _) = new_page(&mut w);
    apply(&mut w, repository(&broken)).unwrap();
    let area = work(&mut w);
    let steps = many_steps(&mut w, &area);
    let mut states = vec![shown(&mut w, &area)];
    let mut undone = 0;
    while undone < steps {
        let applied = w.undo(&owner()).unwrap().unwrap();
        let crate::Operation::Revert { reverted, .. } =
            &w.actions(&[applied.action]).unwrap()[0].operation
        else {
            panic!("an Undo")
        };
        undone += reverted.len();
        states.push(shown(&mut w, &area));
    }
    while w.redo(&owner()).unwrap().is_some() {}
    assert_eq!(shown(&mut w, &area), states[0]);
    let mut w = without(w, &broken);
    for (at, state) in states.iter().enumerate().skip(1) {
        let undone = w.undo(&owner());
        assert!(matches!(undone, Ok(Some(_))), "{at} {undone:?}");
        assert_eq!(shown(&mut w, &area), *state, "{at}");
    }
    for (at, state) in states.iter().enumerate().rev().skip(1) {
        let redone = w.redo(&owner());
        assert!(matches!(redone, Ok(Some(_))), "{at} {redone:?}");
        assert_eq!(shown(&mut w, &area), *state, "{at}");
    }
}

#[test]
fn an_undo_in_an_area_that_cannot_be_read_says_so_and_takes_nothing_else_back() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let area = work(&mut w);
    page_in(&mut w, &area, "Plan");
    let (broken, page) = new_page(&mut w);
    let title = "Porto".into();
    let rename = Mutation::RenamePage { page, title };
    let renamed = apply(&mut w, rename).unwrap().action;
    let mut w = without(w, &broken);
    let newest = |w: &mut Workspace<Flaky>| w.history(None, 1).unwrap()[0].id.clone();
    for _ in 0..2 {
        assert_eq!(w.undo(&owner()), unreadable());
        assert_eq!(w.revert(&owner(), from_ref(&renamed)), unreadable());
        assert_eq!(newest(&mut w), renamed);
    }
    w.store.unreadable = None;
    let undone = w.undo(&owner()).unwrap().unwrap().action;
    let mut w = without(w, &broken);
    assert_eq!(w.redo(&owner()), unreadable());
    assert_eq!(newest(&mut w), undone);
    w.store.unreadable = None;
    w.redo(&owner()).unwrap().unwrap();
    assert_eq!(w.pages(&broken).unwrap()[0].title, "Porto");
}

#[test]
fn beside_an_area_that_cannot_be_read_only_what_it_cannot_hold_is_changed() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (broken, lisbon) = new_page(&mut w);
    let area = work(&mut w);
    let Created::Sources(sources) = created(&mut w, repository(&area)) else {
        panic!("a Source")
    };
    let source = sources[0].clone();
    let removed = apply(&mut w, Mutation::RemoveSource { source }).unwrap();
    let table = new_table(&mut w, &area, "Costs");
    let shown = apply(
        &mut w,
        Mutation::AddTableView {
            page: lisbon.clone(),
            after: None,
            table: table.clone(),
            title: String::new(),
            tabs: Vec::new(),
        },
    )
    .unwrap();
    let Some(Created::Block { view, .. }) = shown.created else {
        panic!("a View")
    };
    let page = lisbon.clone();
    apply(&mut w, Mutation::RemoveView { page, view }).unwrap();
    let deleted = apply(&mut w, Mutation::DeleteTable { block: table }).unwrap();
    w.restore(&owner(), &lisbon, &shown.action).unwrap();
    let name = format!("liquid-core-damaged-{}.csv", std::process::id());
    let file = std::env::temp_dir().join(name);
    std::fs::write(&file, "Boat\nSails\n").unwrap();
    let added = w.add_source(&owner(), &broken, None, file.to_str().unwrap());
    let Some(Created::Source(source)) = added.unwrap().created else {
        panic!("a Source")
    };
    let plan = page_in(&mut w, &area, "Plan");
    let chart = Mutation::AddChartBlock {
        id: None,
        page: plan.clone(),
        after: None,
    };
    let Created::Block { block, view } = created(&mut w, chart) else {
        panic!("a chart")
    };
    let set = Mutation::SetChart {
        page: plan.clone(),
        block,
        setup: ChartSetup {
            kind: ChartKind::Bar,
            source: Some(ChartSource::Source(source)),
            group: None,
            value: ChartValue::Count,
            ..ChartSetup::default()
        },
    };
    let drawn = apply(&mut w, set).unwrap().action;
    add_text(&mut w, &plan, Some(view), "Boats");
    let rows = new_table(&mut w, &area, "Rows");
    let add = Mutation::AddRow {
        block: rows.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let Created::Row(row) = created(&mut w, add) else {
        panic!("a row")
    };
    let ropes = w.row_page(&rows, &row).unwrap();
    add_text(&mut w, &ropes, None, "Ropes");
    let mut w = without(w, &broken);
    assert_eq!(w.revert(&owner(), &[removed.action]), unreadable());
    let refused = w.revert(&owner(), &[deleted.action]);
    assert!(matches!(refused, Err(Error::Storage(_))), "{refused:?}");
    w.restore(&owner(), &plan, &drawn).unwrap();
    apply(&mut w, Mutation::DeleteTable { block: rows }).unwrap();
    w.purge(&owner(), &Purge::Page(ropes)).unwrap();
    std::fs::remove_file(file).unwrap();
}

fn grants(w: &mut Workspace<Flaky>) -> usize {
    let roles = w.roles().unwrap();
    roles.iter().map(|role| role.setup.grants.len()).sum()
}

#[test]
fn an_undo_brings_back_no_right_whose_area_cannot_be_read() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (broken, lisbon) = new_page(&mut w);
    let area = work(&mut w);
    let plan = page_in(&mut w, &area, "Plan");
    let role = |w: &mut Workspace<Flaky>, page: &PageId| {
        let setup = RoleSetup {
            name: "Writer".into(),
            grants: vec![Grant {
                target: Target::Page(page.clone()),
                allows: Allows::ALL,
            }],
            sensitive: Vec::new(),
        };
        let Created::Role(role) = created(w, Mutation::CreateRole { setup }) else {
            panic!("a role")
        };
        role
    };
    let [beside, within] = [&plan, &lisbon].map(|page| role(&mut w, page));
    let mut w = without(w, &broken);
    let held = grants(&mut w) - 2;
    let deleted = [beside, within].map(|role| {
        let delete = Mutation::RemoveRole { role };
        apply(&mut w, delete).unwrap().action
    });
    assert_eq!(grants(&mut w), held);
    let [beside, within] = deleted;
    w.revert(&owner(), &[beside]).unwrap();
    assert_eq!(grants(&mut w), held + 1);
    assert_eq!(w.revert(&owner(), from_ref(&within)), unreadable());
    assert_eq!(grants(&mut w), held + 1);
    w.store.unreadable = None;
    w.revert(&owner(), &[within]).unwrap();
    assert_eq!(grants(&mut w), held + 2);
}

pub(super) fn scribe<S: Store>(w: &mut Workspace<S>) -> Actor {
    let profile = AgentProfileId::new("scribe");
    let allow = Mutation::AllowAgentGrant {
        host: "desk".into(),
        thread: "t1".into(),
        profile: profile.clone(),
        role: Template::CanManage.id(),
        area: None,
        expires: None,
    };
    apply(w, allow).unwrap();
    Actor::Agent {
        profile,
        for_person: PersonId::new("benni"),
        host: "desk".into(),
        host_name: String::new(),
        thread: "t1".into(),
    }
}
