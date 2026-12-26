use std::slice::from_ref;

use liquid_core::{
    ActionId, Actor, Applied, AreaId, BlockId, BlockKind, Cell, ChartSource, ChartValue, Created,
    Error, FieldId, FieldKind, Found, Left, LineSetup, LineStyle, Mutation, Origin, PageId, Place,
    Purge, Request, SectionEdit, SourceKind, Template, TextMark, Used, ViewId,
};

use crate::common::*;
use crate::workspace::kinds;

fn shown(w: &mut Workspace, table: &liquid_core::BlockId) -> Vec<Vec<(FieldId, Cell)>> {
    let rows = w.rows(table, &all()).unwrap().rows;
    rows.into_iter().map(|row| row.cells).collect()
}

#[test]
fn undo_goes_back_through_every_change_of_one_cell() {
    let (mut w, area, _) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let name = w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let hotel = row(&mut w, &costs);
    let texts = ["Hotel", "Hostel", "Tent"].map(|text| Cell::Text(text.into()));
    for text in &texts {
        set_cell(&mut w, &costs, &hotel, &name, text.clone());
    }
    for text in [&texts[1], &texts[0]] {
        w.undo(&owner()).unwrap().unwrap();
        assert_eq!(shown(&mut w, &costs), [[(name.clone(), text.clone())]]);
    }
    for text in &texts[1..] {
        w.redo(&owner()).unwrap().unwrap();
        assert_eq!(shown(&mut w, &costs), [[(name.clone(), text.clone())]]);
    }
}

#[test]
fn redo_brings_back_what_was_written_into_a_block_made_again() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    apply(&mut w, splice(&trip, &note, 5, 0, " shirts")).unwrap();
    for _ in 0..2 {
        for _ in 0..2 {
            w.undo(&owner()).unwrap().unwrap();
        }
        assert!(texts(&mut w, &trip).is_empty());
        for _ in 0..2 {
            w.redo(&owner()).unwrap().unwrap();
        }
        assert_eq!(texts(&mut w, &trip), [["Pack shirts"]]);
    }
}

#[test]
fn undoing_a_revert_brings_back_what_was_added_later() {
    let (mut w, area, _) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let name = w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let add = Mutation::AddRow {
        block: costs.clone(),
        place: liquid_core::Place::Last,
        cells: Vec::new(),
    };
    let added = apply(&mut w, add).unwrap();
    let Some(liquid_core::Created::Row(hotel)) = added.created else {
        panic!("a row")
    };
    let text = Cell::Text("Hotel".into());
    set_cell(&mut w, &costs, &hotel, &name, text.clone());
    w.revert(&owner(), from_ref(&added.action)).unwrap();
    assert!(shown(&mut w, &costs).is_empty());
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut w, &costs), [[(name, text)]]);
}

#[test]
fn undo_takes_out_words_that_an_earlier_undo_had_brought_back() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    let rename = |title: &str| Mutation::RenamePage {
        page: trip.clone(),
        title: title.into(),
    };
    apply(&mut w, splice(&trip, &note, 5, 0, " shirts")).unwrap();
    apply(&mut w, rename("Holiday")).unwrap();
    apply(&mut w, splice(&trip, &note, 5, 7, "")).unwrap();
    for _ in 0..2 {
        w.undo(&owner()).unwrap().unwrap();
        assert_eq!(texts(&mut w, &trip), [["Pack shirts"]]);
        for _ in 0..2 {
            w.undo(&owner()).unwrap().unwrap();
        }
        assert_eq!(texts(&mut w, &trip), [["Pack"]]);
        for _ in 0..3 {
            w.redo(&owner()).unwrap().unwrap();
        }
        assert_eq!(texts(&mut w, &trip), [["Pack"]]);
    }
}

fn views_on(w: &mut Workspace, page: &PageId) -> usize {
    w.views(page, 0, usize::MAX).unwrap().len()
}

#[test]
fn undoing_a_creation_takes_what_was_added_to_it_and_redo_brings_all_back() {
    let (mut w, area, trip) = private_page("Trip");
    let create = |parent: Option<&PageId>, title: &str| Mutation::CreatePage {
        id: None,
        area: area.clone(),
        parent: parent.cloned(),
        title: title.into(),
        table: None,
    };
    let made = apply(&mut w, create(None, "Packing")).unwrap();
    let Some(Created::Page(packing)) = made.created else {
        panic!("a Page")
    };
    let table = Mutation::CreateTable {
        id: None,
        area: area.clone(),
        name: "Costs".into(),
    };
    let listed = apply(&mut w, table).unwrap();
    let Some(Created::Table(costs)) = listed.created else {
        panic!("a Table")
    };
    apply(&mut w, create(Some(&packing), "Shoes")).unwrap();
    row(&mut w, &costs);
    let show = Mutation::AddTableView {
        page: trip.clone(),
        after: None,
        table: costs.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    apply(&mut w, show).unwrap();

    w.revert(&owner(), from_ref(&made.action)).unwrap();
    assert_eq!(w.pages(&area).unwrap().len(), 1);
    w.revert(&owner(), from_ref(&listed.action)).unwrap();
    assert!(w.tables().unwrap().is_empty());
    assert_eq!(views_on(&mut w, &trip), 0);

    for _ in 0..2 {
        w.undo(&owner()).unwrap().unwrap();
    }
    assert_eq!(w.pages(&area).unwrap().len(), 3);
    assert_eq!(w.rows(&costs, &all()).unwrap().rows.len(), 1);
    assert_eq!(views_on(&mut w, &trip), 1);
    assert_eq!(w.table_views(&costs).unwrap().len(), 1);
}

#[test]
fn undoing_the_first_source_of_an_area_keeps_the_second() {
    let (mut w, area, _) = private_page("Trip");
    let folder = Folder::new("first-source");
    let mut add = |name: &str| {
        let path = folder.0.join(name);
        std::fs::write(&path, "City,Cost\nLisbon,900\n").unwrap();
        let path = path.to_str().unwrap();
        w.add_source(&owner(), &area, None, path).unwrap().action
    };
    let first = add("costs.csv");
    add("cities.csv");
    w.revert(&owner(), &[first]).unwrap();
    let names = |w: &mut Workspace| -> Vec<String> {
        let sources = w.sources(&area).unwrap().into_iter();
        sources.map(|source| source.name).collect()
    };
    assert_eq!(names(&mut w), ["cities.csv"]);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(names(&mut w).len(), 2);
}

#[test]
fn undo_passes_over_what_left_nothing_behind() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    apply(&mut w, splice(&trip, &note, 5, 0, "!")).unwrap();
    apply(&mut w, splice(&trip, &note, 5, 1, "")).unwrap();
    w.undo(&owner()).unwrap().unwrap();
    assert!(texts(&mut w, &trip).is_empty());
    w.redo(&owner()).unwrap().unwrap();
    assert_eq!(texts(&mut w, &trip), [["Pack"]]);
}

#[test]
fn restoring_a_page_keeps_who_reads_its_charts() {
    let (mut w, area, trip) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let total = chart(
        &mut w,
        &trip,
        ChartSource::Table(costs.clone()),
        ChartValue::Count,
    );
    let version = w.versions(&trip).unwrap()[0].after.clone();
    let sum = field(&mut w, &costs, "Sum", FieldKind::Formula);
    let set = Mutation::SetFieldFormula {
        block: costs.clone(),
        field: sum,
        formula: format!("SUM({{{trip}.{total}}})"),
    };
    apply(&mut w, set).unwrap();
    section(&mut w, &trip, None, "Note");
    let shown = w.preview(&trip, &version).unwrap();
    let drawn = { shown }.chart(&trip, &total).unwrap().unwrap();
    assert_eq!(drawn.source_name.as_deref(), Some("Costs"));
    w.restore(&owner(), &trip, &version).unwrap();
    assert_eq!(texts(&mut w, &trip), [["Chart"]]);
    let read = w.chart(&trip, &total).unwrap().unwrap();
    assert_eq!(read.used_by, [Used::Table(costs)]);
}

struct Returned {
    w: Workspace,
    trip: PageId,
    view: ViewId,
    before: ActionId,
}

fn a_view_that_waited_for_its_table() -> Returned {
    let (mut w, area, trip) = private_page("Trip");
    let table = Mutation::CreateTable {
        id: None,
        area,
        name: "Costs".into(),
    };
    let made = apply(&mut w, table).unwrap();
    let Some(Created::Table(costs)) = made.created else {
        panic!("a Table")
    };
    let show = Mutation::AddTableView {
        page: trip.clone(),
        after: None,
        table: costs,
        title: String::new(),
        tabs: Vec::new(),
    };
    let shown = apply(&mut w, show).unwrap();
    let gone = w.revert(&owner(), from_ref(&made.action)).unwrap();
    let left = w.restore(&owner(), &trip, &shown.action).unwrap().left;
    assert_eq!((left.views, views_on(&mut w, &trip)), (1, 0));
    w.revert(&owner(), from_ref(&gone.action)).unwrap();
    let views = w.views(&trip, 0, usize::MAX).unwrap();
    assert_eq!(views.len(), 1);
    Returned {
        w,
        trip,
        view: views[0].id.clone(),
        before: made.action,
    }
}

#[test]
fn restoring_a_page_to_before_a_view_takes_out_one_that_waited_for_its_table() {
    let Returned {
        mut w,
        trip,
        before,
        ..
    } = a_view_that_waited_for_its_table();
    w.restore(&owner(), &trip, &before).unwrap();
    assert_eq!(views_on(&mut w, &trip), 0);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(views_on(&mut w, &trip), 1);
}

#[test]
fn a_removed_view_that_once_waited_for_its_table_stays_removed() {
    let Returned {
        mut w, trip, view, ..
    } = a_view_that_waited_for_its_table();
    let remove = Mutation::RemoveView {
        page: trip.clone(),
        view,
    };
    apply(&mut w, remove).unwrap();
    section(&mut w, &trip, None, "Pack");
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(views_on(&mut w, &trip), 0);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(views_on(&mut w, &trip), 1);
}

#[test]
fn a_section_that_came_back_keeps_its_words_when_the_table_above_it_goes_again() {
    let (mut w, area, trip) = private_page("Trip");
    let note = ViewId::parse(&"f".repeat(32)).unwrap();
    let write = Mutation::AddSection {
        page: trip.clone(),
        after: None,
        text: "Pack".into(),
        id: Some(note.clone()),
    };
    let written = apply(&mut w, write).unwrap().action;
    let costs = table_in_area(&mut w, &area, "Costs");
    let made = w.history(None, 1).unwrap()[0].id.clone();
    let removed = w.revert(&owner(), &[written]).unwrap();
    let show = Mutation::AddTableView {
        page: trip.clone(),
        after: None,
        table: costs,
        title: String::new(),
        tabs: Vec::new(),
    };
    apply(&mut w, show).unwrap();
    let (_, upper) = section(&mut w, &trip, None, "Shirts");
    w.revert(&owner(), &[made]).unwrap();
    let back = w.undo(&owner()).unwrap().unwrap();
    w.revert(&owner(), &[removed.action]).unwrap();
    assert_eq!(kinds(&mut w, &trip)[1], BlockKind::Database);
    w.revert(&owner(), &[back.action]).unwrap();
    let views = w.views(&trip, 0, usize::MAX).unwrap();
    let ids: Vec<_> = views.into_iter().map(|view| view.id).collect();
    assert_eq!(ids, [upper, note]);
    assert_eq!(texts(&mut w, &trip), [["Shirts"], ["Pack"]]);
}

#[test]
fn a_value_comes_back_when_restoring_an_earlier_version_is_undone() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    let version = w.versions(&trip).unwrap()[0].after.clone();
    let formula = "SUM(1, 2)".to_owned();
    let write = Mutation::EditSection {
        page: trip.clone(),
        block: note.clone(),
        edits: vec![
            SectionEdit::Splice {
                at: 1,
                delete: 0,
                insert: "Costs  ".into(),
            },
            SectionEdit::Value {
                at: 7,
                formula: formula.clone(),
            },
        ],
    };
    apply(&mut w, write).unwrap();
    let read = |w: &mut Workspace| {
        let mut found = w.section(&trip, &note).unwrap().unwrap();
        let runs = found.iter_mut().flat_map(|line| &mut line.runs);
        for mark in runs.flat_map(|run| &mut run.marks) {
            if let TextMark::Value { id, .. } = mark {
                id.take();
            }
        }
        found
    };
    let written = read(&mut w);
    w.restore(&owner(), &trip, &version).unwrap();
    assert_eq!(texts(&mut w, &trip), [["Pack"]]);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(read(&mut w), written);
}

#[test]
fn undoing_a_late_revert_leaves_what_was_gone_before_it() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    let version = w.versions(&trip).unwrap()[0].after.clone();
    let removed = apply(&mut w, splice(&trip, &note, 1, 4, "")).unwrap();
    let typed = apply(&mut w, splice(&trip, &note, 1, 0, "Tent")).unwrap();
    w.restore(&owner(), &trip, &version).unwrap();
    let steps = [typed.action, removed.action];
    assert_eq!(w.revert(&owner(), &steps), Err(Error::NoChange));
    assert_eq!(texts(&mut w, &trip), [["Pack"]]);
}

#[test]
fn the_first_value_goes_while_a_later_one_stays() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    let value = |at: usize, formula: &str| Mutation::EditSection {
        page: trip.clone(),
        block: note.clone(),
        edits: vec![SectionEdit::Value {
            at,
            formula: formula.into(),
        }],
    };
    let first = apply(&mut w, value(1, "SUM(1, 2)")).unwrap();
    apply(&mut w, value(6, "SUM(3, 4)")).unwrap();
    w.revert(&owner(), &[first.action]).unwrap();
    assert_eq!(texts(&mut w, &trip), [["Pack7"]]);
}

#[test]
fn a_step_that_was_taken_back_is_not_offered_again_after_a_refused_undo() {
    let (mut w, area, trip) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let name = w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let row = row(&mut w, &costs);
    let writer = scribe(&mut w, Template::CanManage);
    let set = |text: &str| Mutation::SetCell {
        block: costs.clone(),
        row: row.clone(),
        field: name.clone(),
        value: Cell::Text(text.into()),
    };
    section(&mut w, &trip, None, "First");
    section(&mut w, &trip, None, "Second");
    let changed = apply(&mut w, set("Hotel")).unwrap().action;
    w.revert(&owner(), &[changed]).unwrap();
    w.undo(&owner()).unwrap().unwrap();
    w.redo(&owner()).unwrap().unwrap();
    let request = Request {
        actor: writer,
        origin: Origin::Cli,
        mutation: set("Train"),
    };
    w.apply(request).unwrap();
    assert_eq!(w.undo(&owner()), Err(Error::Conflict));
    for left in [1, 0] {
        w.undo(&owner()).unwrap().unwrap();
        assert_eq!(views_on(&mut w, &trip), left);
    }
}

#[test]
fn undo_passes_over_what_already_is_as_it_was() {
    let (mut w, area, trip) = private_page("Trip");
    let scribe = scribe(&mut w, liquid_core::Template::CanEdit);
    let costs = table_in_area(&mut w, &area, "Costs");
    let name = w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let hotel = row(&mut w, &costs);
    let (tent, hut) = (Cell::Text("Tent".into()), Cell::Text("Hut".into()));
    section(&mut w, &trip, None, "Pack");
    set_cell(&mut w, &costs, &hotel, &name, tent.clone());
    set_cell(&mut w, &costs, &hotel, &name, hut);
    let request = liquid_core::Request {
        actor: scribe,
        origin: liquid_core::Origin::Cli,
        mutation: Mutation::SetCell {
            block: costs.clone(),
            row: hotel,
            field: name.clone(),
            value: tent.clone(),
        },
    };
    w.apply(request).unwrap();
    assert_eq!(shown(&mut w, &costs), [[(name, tent)]]);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut w, &costs), [Vec::new()]);
}

#[test]
fn a_change_whose_redo_lost_its_content_for_good_is_not_offered_for_revert() {
    let (mut w, area, trip) = private_page("Trip");
    let scribe = scribe(&mut w, liquid_core::Template::CanEdit);
    let made = apply(
        &mut w,
        Mutation::CreateTable {
            id: None,
            area,
            name: "Costs".into(),
        },
    )
    .unwrap();
    let Some(Created::Table(costs)) = made.created else {
        panic!("a Table")
    };
    let reverted = w.revert(&owner(), &[made.action]).unwrap().action;
    w.undo(&owner()).unwrap().unwrap();
    let request = liquid_core::Request {
        actor: scribe,
        origin: liquid_core::Origin::Cli,
        mutation: Mutation::AddTableView {
            page: trip.clone(),
            after: None,
            table: costs,
            title: String::new(),
            tabs: Vec::new(),
        },
    };
    w.apply(request).unwrap();
    w.redo(&owner()).unwrap().unwrap();
    w.purge(&owner(), &liquid_core::Purge::Page(trip)).unwrap();
    let listed = super::entries(&mut w).into_iter();
    let mut listed = listed.filter(|entry| entry.actions.contains(&reverted));
    assert!(!listed.next().unwrap().revertable);
    let refused = w.revert(&owner(), &[reverted]);
    assert_eq!(refused, Err(liquid_core::Error::Purged));
}

const HABITS: &str = r#"import { app, table, text } from "liquid:app";
const habits = table("Habits", { name: text() });
export default app({ tables: { habits }, queries: {}, actions: {} });"#;

#[test]
fn a_revert_is_taken_back_after_a_version_already_brought_the_app_back() {
    let (mut w, _, trip) = app_workspace();
    create_app(&mut w, &trip, HABITS);
    let made = w.history(None, 1).unwrap()[0].id.clone();
    let reverted = w.revert(&owner(), from_ref(&made)).unwrap().action;
    w.restore(&owner(), &trip, &made).unwrap();
    assert_eq!(w.apps().unwrap().len(), 1);
    let again = w.revert(&owner(), &[reverted]);
    assert_eq!(again, Err(liquid_core::Error::NoChange));
    assert_eq!(w.apps().unwrap().len(), 1);
}

#[test]
fn a_version_with_an_app_shows_the_other_views_of_its_tables_as_restoring_it_does() {
    let (mut w, _, trip) = app_workspace();
    create_app(&mut w, &trip, HABITS);
    let made = w.history(None, 1).unwrap()[0].id.clone();
    let habits = w.tables().unwrap()[0].id.clone();
    let add = Mutation::AddTableView {
        page: trip.clone(),
        after: None,
        table: habits.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    let version = apply(&mut w, add).unwrap().action;
    let there = views_on(&mut w, &trip);
    w.revert(&owner(), &[made]).unwrap();
    assert_eq!(views_on(&mut w, &trip), there - 2);
    let mut then = w.preview(&trip, &version).unwrap();
    assert_eq!(views_on(&mut then, &trip), there);
    let restored = w.restore(&owner(), &trip, &version).unwrap();
    assert_eq!((restored.left, views_on(&mut w, &trip)), (NOTHING, there));
}

pub(crate) struct Guest {
    pub(crate) w: Workspace,
    guest: Actor,
}

impl Guest {
    pub(crate) fn new() -> (Self, AreaId, PageId) {
        let (mut w, area, trip) = private_page("Trip");
        let guest = scribe(&mut w, Template::CanEdit);
        (Self { w, guest }, area, trip)
    }

    pub(crate) fn adds(&mut self, mutation: Mutation) -> Applied {
        let request = Request {
            actor: self.guest.clone(),
            origin: Origin::Cli,
            mutation,
        };
        self.w.apply(request).unwrap()
    }

    fn writes(&mut self, page: &PageId, text: &str) {
        self.adds(Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: text.into(),
        });
    }

    fn page(&mut self, area: &AreaId, parent: Option<&PageId>, title: &str) -> PageId {
        let create = Mutation::CreatePage {
            id: None,
            area: area.clone(),
            parent: parent.cloned(),
            title: title.into(),
            table: None,
        };
        let Some(Created::Page(page)) = self.adds(create).created else {
            panic!("a Page")
        };
        page
    }

    fn finds(&mut self, text: &str) -> usize {
        let kinds = [Found::Page, Found::Text, Found::Table, Found::Row];
        let hits = kinds.map(|found| self.w.search(text, found, 5).unwrap().len());
        hits.into_iter().sum()
    }

    pub(crate) fn undone(&mut self) -> Left {
        self.w.undo(&owner()).unwrap().unwrap().left
    }

    pub(crate) fn redone(&mut self) -> Left {
        self.w.redo(&owner()).unwrap().unwrap().left
    }
}

pub(crate) const NOTHING: Left = Left {
    cells: 0,
    texts: 0,
    blocks: 0,
    hidden: 0,
    purged: 0,
    views: 0,
    app_views: 0,
};

#[test]
fn taking_back_a_page_hides_what_others_added_to_it_and_counts_it() {
    let (mut g, area, trip) = Guest::new();
    let packing = page(&mut g.w, &area, "Packing");
    g.writes(&packing, "Suitcase");
    let shoes = g.page(&area, Some(&packing), "Shoes");
    g.writes(&shoes, "Sandals");
    g.writes(&trip, "Elsewhere");
    for hidden in [3, 0] {
        assert_eq!(g.undone(), Left { hidden, ..NOTHING });
        assert_eq!(g.w.pages(&area).unwrap().len(), 1);
        assert_eq!(
            ["Suitcase", "Shoes", "Sandals"].map(|text| g.finds(text)),
            [0; 3]
        );
        assert_eq!(g.finds("Elsewhere"), 1);
        assert_eq!(g.redone(), NOTHING);
        assert_eq!(texts(&mut g.w, &packing), [["Suitcase"]]);
        assert_eq!(texts(&mut g.w, &shoes), [["Sandals"]]);
        assert_eq!(
            ["Suitcase", "Shoes", "Sandals"].map(|text| g.finds(text)),
            [1; 3]
        );
    }
}

#[test]
fn what_was_taken_back_before_is_not_counted_as_hidden() {
    let (mut g, area, _) = Guest::new();
    let create = Mutation::CreatePage {
        id: None,
        area,
        parent: None,
        title: "Packing".into(),
        table: None,
    };
    let made = apply(&mut g.w, create).unwrap();
    let Some(Created::Page(packing)) = made.created else {
        panic!("a Page")
    };
    g.writes(&packing, "Suitcase");
    let rename = Mutation::RenamePage {
        page: packing,
        title: "Luggage".into(),
    };
    let renamed = g.adds(rename).action;
    g.w.revert(&owner(), &[renamed]).unwrap();
    let hidden = Left {
        hidden: 1,
        ..NOTHING
    };
    assert_eq!(g.w.revert(&owner(), &[made.action]).unwrap().left, hidden);
}

#[test]
fn taking_back_an_area_hides_its_pages_and_apps() {
    let (mut g, _, _) = Guest::new();
    let work = area(&mut g.w, "Work");
    let plan = g.page(&work, None, "Plan");
    g.writes(&plan, "Milestones");
    for hidden in [2, 0] {
        assert_eq!(g.undone(), Left { hidden, ..NOTHING });
        assert_eq!(g.w.areas().unwrap().len(), 1);
        assert_eq!(["Plan", "Milestones"].map(|text| g.finds(text)), [0; 2]);
        assert_eq!(g.redone(), NOTHING);
        assert_eq!(g.w.pages(&work).unwrap().len(), 1);
        assert_eq!(texts(&mut g.w, &plan), [["Milestones"]]);
        assert_eq!(["Plan", "Milestones"].map(|text| g.finds(text)), [1; 2]);
    }
}

#[test]
fn taking_back_a_table_hides_the_rows_of_others_with_their_pages() {
    let (mut g, area, _) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let name = g.w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let add = Mutation::AddRow {
        block: costs.clone(),
        place: Place::Last,
        cells: vec![(name, Cell::Text("Hotel".into()))],
    };
    let Some(Created::Row(hotel)) = g.adds(add).created else {
        panic!("a row")
    };
    let page = g.w.row_page(&costs, &hotel).unwrap();
    g.writes(&page, "Breakfast");
    for hidden in [2, 0] {
        assert_eq!(g.undone(), Left { hidden, ..NOTHING });
        assert!(g.w.tables().unwrap().is_empty());
        assert_eq!(["Hotel", "Breakfast"].map(|text| g.finds(text)), [0; 2]);
        assert_eq!(g.redone(), NOTHING);
        assert_eq!(["Hotel", "Breakfast"].map(|text| g.finds(text)), [1; 2]);
        assert_eq!(texts(&mut g.w, &page), [["Breakfast"]]);
    }
}

#[test]
fn taking_back_a_row_hides_the_page_others_wrote_for_it() {
    let (mut g, area, _) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let name = g.w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let hotel = row(&mut g.w, &costs);
    let page = g.w.row_page(&costs, &hotel).unwrap();
    g.writes(&page, "Breakfast");
    let set = Mutation::SetCell {
        block: costs.clone(),
        row: hotel,
        field: name,
        value: Cell::Text("Hotel".into()),
    };
    g.adds(set);
    for hidden in [2, 0] {
        assert_eq!(g.undone(), Left { hidden, ..NOTHING });
        assert_eq!(["Hotel", "Breakfast"].map(|text| g.finds(text)), [0; 2]);
        assert_eq!(g.redone(), NOTHING);
        assert_eq!(texts(&mut g.w, &page), [["Breakfast"]]);
        assert_eq!(shown(&mut g.w, &costs).len(), 1);
    }
}

#[test]
fn a_page_deleted_for_good_stays_gone_and_is_counted() {
    let (mut w, area, trip) = private_page("Trip");
    let create = Mutation::CreatePage {
        id: None,
        area: area.clone(),
        parent: Some(trip.clone()),
        title: "Shoes".into(),
        table: None,
    };
    let Created::Page(shoes) = created(&mut w, create) else {
        panic!("a Page")
    };
    let delete = Mutation::DeletePage { page: trip.clone() };
    let deleted = apply(&mut w, delete).unwrap().action;
    w.purge(&owner(), &Purge::Page(shoes)).unwrap();
    let back = w.revert(&owner(), &[deleted]).unwrap();
    let purged = Left {
        purged: 1,
        ..NOTHING
    };
    assert_eq!(back.left, purged);
    let pages = w.pages(&area).unwrap();
    assert_eq!((pages.len(), &pages[0].id), (1, &trip));
}

#[test]
fn a_change_in_a_removed_row_names_the_removal_as_what_came_later() {
    let (mut w, area, _) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let name = w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let hotel = row(&mut w, &costs);
    let set = Mutation::SetCell {
        block: costs.clone(),
        row: hotel.clone(),
        field: name,
        value: Cell::Text("Hotel".into()),
    };
    let set = apply(&mut w, set).unwrap().action;
    let remove = Mutation::RemoveRow {
        block: costs,
        row: hotel,
    };
    let removed = apply(&mut w, remove).unwrap().action;
    assert_eq!(w.revert(&owner(), from_ref(&set)), Err(Error::Conflict));
    let later = w.later_change(&[set]).unwrap().map(|(id, _)| id);
    assert_eq!(later, Some(removed));
}

#[test]
fn a_chart_that_returns_knows_the_table_that_came_back_before_it() {
    let (mut w, area, trip) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let spent = chart(&mut w, &trip, ChartSource::Table(costs), ChartValue::Count);
    let create = Mutation::CreateTable {
        id: None,
        area,
        name: "Totals".into(),
    };
    let made = apply(&mut w, create).unwrap();
    let Some(Created::Table(totals)) = made.created else {
        panic!("a Table")
    };
    let total = field(&mut w, &totals, "Total", FieldKind::Formula);
    let reads = Mutation::SetFieldFormula {
        block: totals.clone(),
        field: total,
        formula: format!("SUM({{{trip}.{spent}}})"),
    };
    apply(&mut w, reads).unwrap();
    let hidden = w.revert(&owner(), &[made.action]).unwrap().action;
    let view = w.views(&trip, 0, 5).unwrap()[0].id.clone();
    let remove = Mutation::RemoveView {
        page: trip.clone(),
        view,
    };
    let removed = apply(&mut w, remove).unwrap().action;
    w.revert(&owner(), &[hidden]).unwrap();
    w.revert(&owner(), &[removed]).unwrap();
    let chart = w.chart(&trip, &spent).unwrap().unwrap();
    assert_eq!(chart.used_by, [Used::Table(totals)]);
}

#[test]
fn a_page_put_back_under_a_deleted_page_keeps_its_subpages() {
    let (mut w, area, trip) = private_page("Trip");
    let under = |parent: &PageId, title: &str| Mutation::CreatePage {
        id: None,
        area: area.clone(),
        parent: Some(parent.clone()),
        title: title.into(),
        table: None,
    };
    let mut add = |parent: &PageId, title: &str| match created(&mut w, under(parent, title)) {
        Created::Page(page) => page,
        _ => panic!("a Page"),
    };
    let packing = add(&trip, "Packing");
    let shoes = add(&packing, "Shoes");
    let out = Mutation::MovePage {
        page: packing.clone(),
        parent: None,
        place: Place::Last,
    };
    let moved = apply(&mut w, out).unwrap().action;
    apply(&mut w, Mutation::DeletePage { page: trip }).unwrap();
    w.revert(&owner(), &[moved]).unwrap();
    let pages = w.pages(&area).unwrap().into_iter();
    let placed: Vec<_> = pages.map(|page| (page.id, page.parent)).collect();
    assert_eq!(placed, [(packing.clone(), None), (shoes, Some(packing))]);
}

#[test]
fn a_view_brought_back_goes_once_its_table_is_deleted_for_good() {
    let (mut w, area, trip) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let show = Mutation::AddTableView {
        page: trip.clone(),
        after: None,
        table: costs.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    let (_, view) = block(&mut w, show);
    let remove = Mutation::RemoveView {
        page: trip.clone(),
        view,
    };
    let removed = apply(&mut w, remove).unwrap().action;
    let delete = Mutation::DeleteTable {
        block: costs.clone(),
    };
    apply(&mut w, delete).unwrap();
    w.revert(&owner(), &[removed]).unwrap();
    w.purge(&owner(), &Purge::Table(costs)).unwrap();
    assert_eq!(views_on(&mut w, &trip), 0);
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(views_on(&mut w, &trip), 0);
}

#[test]
fn a_view_returns_with_its_table_when_its_page_came_back_first() {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let costs = table_in_area(&mut w, &area, "Costs");
    let show = Mutation::AddTableView {
        page: plan.clone(),
        after: None,
        table: costs.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    apply(&mut w, show).unwrap();
    let delete = Mutation::DeletePage { page: plan.clone() };
    let page_gone = apply(&mut w, delete).unwrap().action;
    let delete = Mutation::DeleteTable {
        block: costs.clone(),
    };
    let table_gone = apply(&mut w, delete).unwrap().action;
    w.revert(&owner(), &[page_gone]).unwrap();
    assert_eq!(views_on(&mut w, &plan), 0);
    let back = w.revert(&owner(), &[table_gone]).unwrap().action;
    assert_eq!(views_on(&mut w, &plan), 1);
    assert_eq!(w.table_views(&costs).unwrap().len(), 1);
    w.revert(&owner(), &[back]).unwrap();
    assert_eq!(views_on(&mut w, &plan), 0);
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(views_on(&mut w, &plan), 0);
}

#[test]
fn comments_of_others_go_with_what_they_stand_on_and_are_counted() {
    let (mut g, area, _) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let hotel = row(&mut g.w, &costs);
    let hotel = g.w.row_page(&costs, &hotel).unwrap();
    let hidden = Left {
        hidden: 1,
        ..NOTHING
    };
    for (on, text) in [(hotel, "Too dear"), (page(&mut g.w, &area, "Plan"), "Why?")] {
        g.adds(Mutation::AddComment {
            page: on.clone(),
            text: text.into(),
            answers: None,
            id: None,
        });
    }
    for text in ["Why?", "Too dear"] {
        assert_eq!(g.undone(), hidden);
        assert!(g.w.search(text, Found::Comment, 9).unwrap().is_empty());
    }
    for text in ["Too dear", "Why?"] {
        assert_eq!(g.redone(), NOTHING);
        assert_eq!(g.w.search(text, Found::Comment, 9).unwrap().len(), 1);
    }
}

#[test]
fn a_view_that_waits_for_its_deleted_table_is_told_and_returns_with_it() {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let (costs, view) = table(&mut w, &plan, "Costs");
    let write = |w: &mut Workspace, text: &str| {
        let add = Mutation::AddSection {
            page: plan.clone(),
            after: None,
            text: text.into(),
            id: None,
        };
        apply(w, add).unwrap().action
    };
    let version = write(&mut w, "Before");
    let waits = Left {
        views: 1,
        ..NOTHING
    };
    let remove = Mutation::RemoveView {
        page: plan.clone(),
        view,
    };
    let removed = apply(&mut w, remove).unwrap().action;
    let delete = |w: &mut Workspace| {
        let block = costs.clone();
        apply(w, Mutation::DeleteTable { block }).unwrap().action
    };
    let shown = |w: &mut Workspace| w.table_views(&costs).unwrap().len();

    let gone = delete(&mut w);
    assert_eq!(w.revert(&owner(), &[removed]).unwrap().left, waits);
    assert_eq!(views_on(&mut w, &plan), 1);
    let back = w.revert(&owner(), &[gone]).unwrap();
    assert_eq!((back.left, shown(&mut w)), (NOTHING, 1));

    let gone = delete(&mut w);
    assert_eq!(views_on(&mut w, &plan), 1);
    let restored = w.restore(&owner(), &plan, &version).unwrap();
    assert_eq!((restored.left, views_on(&mut w, &plan)), (waits, 1));
    let back = w.revert(&owner(), &[gone]).unwrap();
    assert_eq!((back.left, shown(&mut w)), (NOTHING, 1));

    let version = write(&mut w, "After");
    delete(&mut w);
    w.purge(&owner(), &Purge::Table(costs.clone())).unwrap();
    write(&mut w, "Last");
    let restored = w.restore(&owner(), &plan, &version).unwrap();
    assert_eq!(restored.left, NOTHING);
}

#[test]
fn a_view_that_waited_for_its_table_goes_again_once_the_table_is_back() {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let (costs, view) = table(&mut w, &plan, "Costs");
    let remove = Mutation::RemoveView {
        page: plan.clone(),
        view,
    };
    let removed = apply(&mut w, remove).unwrap().action;
    let block = costs.clone();
    let gone = apply(&mut w, Mutation::DeleteTable { block })
        .unwrap()
        .action;
    let back = w.revert(&owner(), &[removed]).unwrap().action;
    w.revert(&owner(), &[gone]).unwrap();
    let shown = |w: &mut Workspace| (views_on(w, &plan), w.table_views(&costs).unwrap().len());
    assert_eq!(shown(&mut w), (1, 1));
    w.revert(&owner(), &[back]).unwrap();
    assert_eq!(shown(&mut w), (0, 0));
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut w), (1, 1));
}

#[test]
fn a_view_that_waits_for_its_app_is_told_apart() {
    let (mut w, area, trip) = app_workspace();
    let plan = page(&mut w, &area, "Plan");
    let source = r#"import { app } from "liquid:app";
export default app({ tables: {}, queries: {}, actions: {} });"#;
    let (app, _) = create_app(&mut w, &trip, source);
    let made = w.history(None, 1).unwrap()[0].id.clone();
    let other = page(&mut w, &area, "Other");
    let [_, view] = [&other, &plan].map(|page| {
        let show = Mutation::AddAppView {
            page: page.clone(),
            after: None,
            app: app.clone(),
            title: String::new(),
        };
        block(&mut w, show).1
    });
    let remove = Mutation::RemoveView {
        page: plan.clone(),
        view,
    };
    let removed = apply(&mut w, remove).unwrap().action;
    let gone = w.revert(&owner(), from_ref(&made)).unwrap().action;
    assert_eq!(views_on(&mut w, &other), 0);
    let waits = Left {
        app_views: 1,
        ..NOTHING
    };
    assert_eq!(w.revert(&owner(), &[removed]).unwrap().left, waits);
    assert_eq!(views_on(&mut w, &plan), 0);
    assert_eq!(w.revert(&owner(), &[gone]).unwrap().left, NOTHING);
    let shown = |w: &mut Workspace| [&trip, &plan, &other].map(|page| views_on(w, page));
    assert_eq!(shown(&mut w), [1, 1, 1]);

    w.revert(&owner(), from_ref(&made)).unwrap();
    assert_eq!(shown(&mut w), [0, 0, 0]);
    let restored = w.restore(&owner(), &trip, &made).unwrap();
    assert_eq!((restored.left, shown(&mut w)), (NOTHING, [1, 1, 1]));
}

#[test]
fn a_command_for_many_rows_goes_back_in_each_row_beside_others() {
    let (mut g, area, _) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let name = g.w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let named = |text: &str| vec![(name.clone(), Cell::Text(text.into()))];
    let is = |g: &mut Guest, texts: &[&str]| {
        let cells: Vec<_> = texts.iter().map(|text| named(text)).collect();
        assert_eq!(shown(&mut g.w, &costs), cells);
    };
    let add = Mutation::AddRows {
        block: costs.clone(),
        rows: ["Hotel", "Train", "Museum"].map(named).to_vec(),
    };
    let Some(Created::Rows(rows)) = apply(&mut g.w, add).unwrap().created else {
        panic!("rows")
    };
    let page = g.w.row_page(&costs, &rows[1]).unwrap();
    g.writes(&page, "Seat");
    for hidden in [1, 0] {
        assert_eq!(g.undone(), Left { hidden, ..NOTHING });
        is(&mut g, &[]);
        assert_eq!(g.redone(), NOTHING);
        is(&mut g, &["Hotel", "Train", "Museum"]);
        assert_eq!(texts(&mut g.w, &page), [["Seat"]]);
    }
    let set = Mutation::SetRows {
        block: costs.clone(),
        sets: vec![(rows.clone(), named("Booked"))],
        placed: None,
    };
    apply(&mut g.w, set).unwrap();
    g.adds(Mutation::SetCell {
        block: costs.clone(),
        row: rows[1].clone(),
        field: name.clone(),
        value: Cell::Text("Late".into()),
    });
    assert_eq!(
        g.undone(),
        Left {
            cells: 1,
            ..NOTHING
        }
    );
    is(&mut g, &["Hotel", "Late", "Museum"]);
    g.redone();
    is(&mut g, &["Booked", "Late", "Booked"]);
    let remove = Mutation::RemoveRows {
        block: costs.clone(),
        rows,
    };
    apply(&mut g.w, remove).unwrap();
    is(&mut g, &[]);
    assert_eq!(g.undone(), NOTHING);
    is(&mut g, &["Booked", "Late", "Booked"]);
    assert_eq!(texts(&mut g.w, &page), [["Seat"]]);
}

#[test]
fn a_chart_is_told_when_a_line_reads_it_again_or_no_longer() {
    let (mut w, area, page) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let from = ChartSource::Table(costs);
    let chart = chart(&mut w, &page, from, ChartValue::Count);
    let (block, line) = calculation(&mut w, &page);
    let told = |applied: &Applied| {
        let told = liquid_core::Changed::Block(page.clone(), chart.clone());
        applied.changed.contains(&told)
    };
    let set = |formula: &str| Mutation::SetLine {
        page: page.clone(),
        block: block.clone(),
        line: line.clone(),
        setup: LineSetup {
            label: String::new(),
            formula: formula.into(),
            style: LineStyle::Plain,
        },
    };
    let reads = format!("SUM({{{page}.{chart}}})");
    assert!(told(&apply(&mut w, set(&reads)).unwrap()));
    apply(&mut w, set("1 + 1")).unwrap();
    assert!(told(&apply(&mut w, set(&reads)).unwrap()));
    assert!(told(&w.undo(&owner()).unwrap().unwrap()));
    assert!(told(&w.redo(&owner()).unwrap().unwrap()));
}

#[test]
fn a_page_that_comes_back_counts_at_its_source_beside_a_value() {
    let (mut g, area, page) = Guest::new();
    let folder = Folder::new("returned-source");
    let path = folder.0.join("a.csv");
    std::fs::write(&path, "City,Cost\nLisbon,900\n").unwrap();
    let path = path.to_str().unwrap();
    let added = g.w.add_source(&owner(), &area, Some(&page), path).unwrap();
    let Some(Created::Source(source)) = added.created else {
        panic!("no Source")
    };
    section(&mut g.w, &page, None, "Sum ");
    let text = g.w.views(&page, 0, 9).unwrap()[0].block.clone();
    let chart = chart_block(&mut g.w, &page);
    let from = ChartSource::Source(source.clone());
    apply(&mut g.w, set_chart(&page, &chart, from, ChartValue::Count)).unwrap();
    let value = SectionEdit::Value {
        at: 4,
        formula: format!("SUM({{{page}.{chart}}})"),
    };
    apply(
        &mut g.w,
        Mutation::EditSection {
            page: page.clone(),
            block: text,
            edits: vec![value],
        },
    )
    .unwrap();
    let users = |w: &mut Workspace| w.source_users(&source).map_or(0, |users| users.len());
    assert_eq!(users(&mut g.w), 1);
    apply(&mut g.w, Mutation::DeletePage { page }).unwrap();
    assert_eq!(users(&mut g.w), 0);
    g.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(users(&mut g.w), 1);
    g.w.redo(&owner()).unwrap().unwrap();
    assert_eq!(users(&mut g.w), 0);
    g.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(users(&mut g.w), 1);
}

#[test]
fn what_an_agent_wrote_counts_again_once_a_revert_of_it_was_undone() {
    let (mut g, area, _) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let made = g.w.history(None, 1).unwrap()[0].id.clone();
    let added = g
        .adds(Mutation::AddRow {
            block: costs,
            place: Place::Last,
            cells: Vec::new(),
        })
        .action;
    g.w.revert(&owner(), &[added]).unwrap();
    g.undone();
    let left = g.w.revert(&owner(), &[made]).unwrap().left;
    assert_eq!(
        left,
        Left {
            hidden: 1,
            ..NOTHING
        }
    );
}

#[test]
fn a_restore_that_left_a_view_waiting_names_nothing_as_deleted_for_good() {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let (costs, _) = table(&mut w, &plan, "Costs");
    section(&mut w, &plan, None, "Before");
    let version = w.history(None, 1).unwrap()[0].id.clone();
    let block = costs.clone();
    apply(&mut w, Mutation::DeleteTable { block }).unwrap();
    section(&mut w, &plan, None, "After");
    let restored = w.restore(&owner(), &plan, &version).unwrap().action;
    w.purge(&owner(), &Purge::Table(costs)).unwrap();
    assert_eq!(w.revert(&owner(), &[restored]).unwrap().left, NOTHING);
}

fn deleted(w: &mut Workspace, page: &PageId) -> ActionId {
    let page = page.clone();
    apply(w, Mutation::DeletePage { page }).unwrap().action
}

#[test]
fn a_view_that_waits_on_a_deleted_page_is_not_told() {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let (costs, view) = table(&mut w, &plan, "Costs");
    let remove = Mutation::RemoveView {
        page: plan.clone(),
        view,
    };
    let removed = apply(&mut w, remove).unwrap().action;
    apply(&mut w, Mutation::DeleteTable { block: costs }).unwrap();
    deleted(&mut w, &plan);
    assert_eq!(w.revert(&owner(), &[removed]).unwrap().left, NOTHING);
}

#[test]
fn a_source_deleted_for_good_is_counted_only_by_the_step_that_would_bring_it_back() {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let add = Mutation::AddSource {
        area,
        parent: Some(plan.clone()),
        name: "list.txt".into(),
        kind: SourceKind::File,
    };
    let Some(Created::Source(list)) = apply(&mut w, add).unwrap().created else {
        panic!("a Source")
    };
    deleted(&mut w, &plan);
    w.purge(&owner(), &Purge::Source(list)).unwrap();
    let gone = Left {
        purged: 1,
        ..NOTHING
    };
    assert_eq!(w.undo(&owner()).unwrap().unwrap().left, gone);
    assert_eq!(w.redo(&owner()).unwrap().unwrap().left, NOTHING);
    assert_eq!(w.undo(&owner()).unwrap().unwrap().left, NOTHING);
}

#[test]
fn a_word_returns_to_its_place_after_earlier_versions_were_deleted_for_good() {
    for words in 0..8 {
        let (mut w, _, trip) = private_page("Trip");
        let (block, _) = section(&mut w, &trip, None, "One ");
        for _ in 0..words {
            section(&mut w, &trip, None, "Gone ");
            w.undo(&owner()).unwrap().unwrap();
        }
        let typed = apply(&mut w, splice(&trip, &block, 5, 0, "Two ")).unwrap();
        let back = w.revert(&owner(), &[typed.action]).unwrap().action;
        w.revert(&owner(), &[back]).unwrap();
        apply(&mut w, splice(&trip, &block, 9, 0, "Four ")).unwrap();
        w.purge(&owner(), &Purge::Page(trip.clone())).unwrap();
        apply(&mut w, splice(&trip, &block, 9, 0, "Three ")).unwrap();
        let back = w.undo(&owner()).unwrap().unwrap().action;
        apply(&mut w, splice(&trip, &block, 1, 0, "Zero ")).unwrap();
        w.revert(&owner(), &[back]).unwrap();
        let text = texts(&mut w, &trip).concat().concat();
        assert_eq!(text, "Zero One Two Three Four ", "{words}");
    }
}

#[test]
fn a_row_taken_back_is_no_longer_found_when_its_page_shows_its_table() {
    let (mut g, area, _) = Guest::new();
    let costs = table_in_area(&mut g.w, &area, "Costs");
    let name = g.w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let add = Mutation::AddRow {
        block: costs.clone(),
        place: Place::Last,
        cells: vec![(name, Cell::Text("Hotel".into()))],
    };
    let Some(Created::Row(row)) = apply(&mut g.w, add).unwrap().created else {
        panic!("a row")
    };
    let page = g.w.row_page(&costs, &row).unwrap();
    g.adds(Mutation::AddTableView {
        page,
        after: None,
        table: costs,
        title: String::new(),
        tabs: Vec::new(),
    });
    for _ in 0..2 {
        g.undone();
        assert_eq!(g.finds("Hotel"), 0);
        g.redone();
        assert_eq!(g.finds("Hotel"), 1);
    }
}

#[test]
fn a_view_taken_back_after_its_table_returned_does_not_wait_for_it_again() {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let (costs, view) = table(&mut w, &plan, "Costs");
    let remove = Mutation::RemoveView {
        page: plan.clone(),
        view,
    };
    let removed = apply(&mut w, remove).unwrap().action;
    let delete = Mutation::DeleteTable { block: costs };
    let gone = apply(&mut w, delete).unwrap().action;
    let waits = w.revert(&owner(), &[removed]).unwrap().action;
    let back = w.revert(&owner(), &[gone]).unwrap().action;
    assert_eq!(views_on(&mut w, &plan), 1);
    w.revert(&owner(), &[waits]).unwrap();
    let again = w.revert(&owner(), &[back]).unwrap();
    assert_eq!(again.left, NOTHING);
    w.revert(&owner(), &[again.action]).unwrap();
    assert_eq!(views_on(&mut w, &plan), 0);
}

#[test]
fn a_view_whose_adding_is_taken_back_while_it_waits_does_not_return_with_its_table() {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let costs = table_in_area(&mut w, &area, "Costs");
    let show = Mutation::AddTableView {
        page: plan.clone(),
        after: None,
        table: costs.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    let added = apply(&mut w, show).unwrap().action;
    let delete = Mutation::DeleteTable { block: costs };
    let gone = apply(&mut w, delete).unwrap().action;
    w.restore(&owner(), &plan, &added).unwrap();
    let back = w.revert(&owner(), &[gone]).unwrap().action;
    assert_eq!(views_on(&mut w, &plan), 1);
    let again = w.revert(&owner(), &[back]).unwrap().action;
    w.revert(&owner(), &[added]).unwrap();
    w.revert(&owner(), &[again]).unwrap();
    assert_eq!(w.tables().unwrap().len(), 1);
    assert_eq!(views_on(&mut w, &plan), 0);
}

#[test]
fn a_view_that_returned_does_not_wait_again_for_the_table_it_shows() {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let costs = table_in_area(&mut w, &area, "Costs");
    let show = Mutation::AddTableView {
        page: plan.clone(),
        after: None,
        table: costs.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    let added = apply(&mut w, show).unwrap().action;
    let delete = Mutation::DeleteTable { block: costs };
    apply(&mut w, delete).unwrap();
    w.restore(&owner(), &plan, &added).unwrap();
    let without = w.undo(&owner()).unwrap().unwrap().action;
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(views_on(&mut w, &plan), 1);
    let again = w.revert(&owner(), &[without]);
    assert!(matches!(again, Err(Error::NoChange)), "{again:?}");
    assert_eq!(views_on(&mut w, &plan), 1);
}

#[test]
fn a_version_in_which_a_view_waited_does_not_tell_it_again() {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let (costs, _) = table(&mut w, &plan, "Costs");
    section(&mut w, &plan, None, "Before");
    let before = w.history(None, 1).unwrap()[0].id.clone();
    let delete = Mutation::DeleteTable { block: costs };
    let gone = apply(&mut w, delete.clone()).unwrap().action;
    section(&mut w, &plan, None, "After");
    let after = w.history(None, 1).unwrap()[0].id.clone();
    let waits = Left {
        views: 1,
        ..NOTHING
    };
    assert_eq!(w.restore(&owner(), &plan, &before).unwrap().left, waits);
    section(&mut w, &plan, None, "Later");
    let waiting = w.history(None, 1).unwrap()[0].id.clone();
    assert_eq!(w.restore(&owner(), &plan, &after).unwrap().left, NOTHING);
    w.revert(&owner(), &[gone]).unwrap();
    apply(&mut w, delete).unwrap();
    assert_eq!(w.restore(&owner(), &plan, &waiting).unwrap().left, NOTHING);
}

#[test]
fn a_page_deleted_with_an_app_counts_only_what_went_for_good() {
    let (mut w, area, _) = app_workspace();
    let plan = page(&mut w, &area, "Plan");
    let (app, _) = create_app(&mut w, &plan, HABITS);
    let table = w.tables().unwrap()[0].id.clone();
    let add = Mutation::AddTableView {
        page: plan.clone(),
        after: None,
        table,
        title: String::new(),
        tabs: Vec::new(),
    };
    apply(&mut w, add).unwrap();
    deleted(&mut w, &plan);
    w.undo(&owner()).unwrap().unwrap();
    let again = w.redo(&owner()).unwrap().unwrap().action;
    w.purge(&owner(), &Purge::App(app)).unwrap();
    let back = w.revert(&owner(), &[again]).unwrap().left;
    assert_eq!(
        back,
        Left {
            purged: 3,
            ..NOTHING
        }
    );
}

#[test]
fn text_joined_when_a_table_or_an_app_goes_is_found_once() {
    let (mut w, area, trip) = app_workspace();
    let costs = table_in_area(&mut w, &area, "Costs");
    let made = w.history(None, 1).unwrap()[0].id.clone();
    create_app(&mut w, &trip, HABITS);
    let app = w.history(None, 1).unwrap()[0].id.clone();
    let mut tables = w.tables().unwrap().into_iter().map(|table| table.id);
    let habits = tables.find(|table| *table != costs).unwrap();
    let mut shows = |table: BlockId, text: &str| {
        let plan = page(&mut w, &area, text);
        let upper = section(&mut w, &plan, None, "Upper").1;
        let add = Mutation::AddTableView {
            page: plan.clone(),
            after: Some(upper),
            table,
            title: String::new(),
            tabs: Vec::new(),
        };
        let view = block(&mut w, add).1;
        section(&mut w, &plan, Some(&view), text);
        plan
    };
    let plans = [shows(costs, "Hotel"), shows(habits, "Train")];
    w.revert(&owner(), &[made]).unwrap();
    w.revert(&owner(), &[app]).unwrap();
    for (plan, text) in plans.iter().zip(["Hotel", "Train"]) {
        assert_eq!(views_on(&mut w, plan), 1, "{text}");
        assert_eq!(w.search(text, Found::Text, 5).unwrap().len(), 1);
    }
}

#[test]
fn a_waiting_view_that_is_taken_back_no_longer_waits() {
    for made_again in [false, true] {
        let (mut w, area, _) = private_page("Trip");
        let plan = page(&mut w, &area, "Plan");
        let before = w.history(None, 1).unwrap()[0].id.clone();
        section(&mut w, &plan, None, "First");
        let costs = table_in_area(&mut w, &area, "Costs");
        let made = w.history(None, 1).unwrap()[0].id.clone();
        let add = Mutation::AddTableView {
            page: plan.clone(),
            after: None,
            table: costs,
            title: String::new(),
            tabs: Vec::new(),
        };
        let added = apply(&mut w, add).unwrap().action;
        let mut taken = added.clone();
        if made_again {
            w.restore(&owner(), &plan, &before).unwrap();
            taken = w.undo(&owner()).unwrap().unwrap().action;
        }
        let view = w.views(&plan, 0, usize::MAX).unwrap().remove(0).id;
        let page = plan.clone();
        apply(&mut w, Mutation::RemoveView { page, view }).unwrap();
        let gone = w.revert(&owner(), &[made]).unwrap().action;
        let waits = w.restore(&owner(), &plan, &added).unwrap().left;
        assert_eq!(waits.views, 1);
        w.revert(&owner(), &[taken]).unwrap();
        w.revert(&owner(), &[gone]).unwrap();
        let tables = w.views(&plan, 0, usize::MAX).unwrap().into_iter();
        let tables = tables.filter(|view| view.kind == BlockKind::Database);
        assert_eq!(tables.count(), 0, "{made_again}");
    }
}

#[test]
fn a_table_knows_a_view_that_waited_once_a_version_brings_its_app_back() {
    let (mut w, area, trip) = app_workspace();
    create_app(&mut w, &trip, HABITS);
    let made = w.history(None, 1).unwrap()[0].id.clone();
    let habits = w.tables().unwrap()[0].id.clone();
    let plan = page(&mut w, &area, "Plan");
    let add = Mutation::AddTableView {
        page: plan.clone(),
        after: None,
        table: habits.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    let added = apply(&mut w, add).unwrap().action;
    let view = w.views(&trip, 0, usize::MAX).unwrap().pop().unwrap().id;
    let page = trip.clone();
    apply(&mut w, Mutation::RemoveView { page, view }).unwrap();
    w.restore(&owner(), &plan, &added).unwrap();
    w.restore(&owner(), &trip, &made).unwrap();
    assert_eq!(views_on(&mut w, &plan), 1);
    assert_eq!(w.table_views(&habits).unwrap().len(), 1);
}

#[test]
fn a_value_shows_a_chart_that_was_taken_back_twice_and_returns() {
    let (mut w, area, trip) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    row(&mut w, &costs);
    let from = ChartSource::Table(costs);
    let chart = chart(&mut w, &trip, from, ChartValue::Count);
    let set = w.history(None, 1).unwrap()[0].id.clone();
    let source = w.undo(&owner()).unwrap().unwrap().action;
    let gone = w.undo(&owner()).unwrap().unwrap().action;
    w.revert(&owner(), &[source]).unwrap();
    w.restore(&owner(), &trip, &set).unwrap();
    let plan = page(&mut w, &area, "Plan");
    let (sum, _) = section(&mut w, &plan, None, "Sum ");
    let value = SectionEdit::Value {
        at: 5,
        formula: format!("SUM({{{trip}.{chart}}})"),
    };
    let edit = Mutation::EditSection {
        page: plan.clone(),
        block: sum.clone(),
        edits: vec![value],
    };
    apply(&mut w, edit).unwrap();
    let views = w.views(&trip, 0, usize::MAX).unwrap().into_iter();
    let view = views.rev().find(|view| view.block == chart).unwrap().id;
    let page = trip.clone();
    apply(&mut w, Mutation::RemoveView { page, view }).unwrap();
    w.revert(&owner(), &[gone]).unwrap();
    let text = texts(&mut w, &plan).concat().concat();
    assert_eq!(text, "Sum 1");
}

#[test]
fn reverting_a_change_to_a_removed_calculation_line_is_refused_and_leaves_no_step() {
    let (mut w, _, page) = private_page("Trip");
    let (block, id) = calculation(&mut w, &page);
    let line = |label: &str| LineSetup {
        label: label.into(),
        formula: "1".into(),
        style: LineStyle::Plain,
    };
    let set = Mutation::SetLine {
        page: page.clone(),
        block: block.clone(),
        line: id.clone(),
        setup: line("Rent"),
    };
    let set = apply(&mut w, set).unwrap().action;
    let add = Mutation::AddLine {
        page: page.clone(),
        block: block.clone(),
        after: Some(id.clone()),
        line: line("Food"),
    };
    apply(&mut w, add).unwrap();
    let remove = Mutation::RemoveLine {
        page,
        block,
        line: id,
    };
    apply(&mut w, remove).unwrap();
    let steps = w.history(None, usize::MAX).unwrap().len();
    let refused = w.revert(&owner(), from_ref(&set)).map(|_| ());
    assert_eq!(refused, Err(Error::NoChange));
    assert_eq!(w.history(None, usize::MAX).unwrap().len(), steps);
}
