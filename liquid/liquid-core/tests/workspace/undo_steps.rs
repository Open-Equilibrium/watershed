use std::slice::from_ref;

use liquid_core::{
    Actor, Applied, AreaId, BlockId, BlockKind, Cell, ChartSource, ChartValue, Created, Error,
    FieldId, FieldKind, Found, Left, Mutation, PageId, Place, Purge, SectionEdit, Template,
    TextMark, Used, ViewId,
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
    let (costs, name) = titled_table(&mut w, &area, "Costs");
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
    let (costs, name) = titled_table(&mut w, &area, "Costs");
    let added = apply(&mut w, new_row(&costs, Vec::new())).unwrap();
    let hotel = id_of!(Row, added.created.unwrap());
    let text = Cell::Text("Hotel".into());
    set_cell(&mut w, &costs, &hotel, &name, text.clone());
    w.revert(&owner(), from_ref(&added.action)).unwrap();
    assert!(shown(&mut w, &costs).is_empty());
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut w, &costs), [[(name, text)]]);
}

fn views_on(w: &mut Workspace, page: &PageId) -> usize {
    w.views(page, 0, usize::MAX).unwrap().len()
}

#[test]
fn undoing_a_creation_takes_what_was_added_to_it_and_redo_brings_all_back() {
    let (mut w, area, trip) = private_page("Trip");
    let create = |parent: Option<&PageId>, title: &str| new_page(&area, parent, title);
    let made = apply(&mut w, create(None, "Packing")).unwrap();
    let packing = id_of!(Page, made.created.unwrap());
    let table = Mutation::CreateTable {
        id: None,
        area: area.clone(),
        name: "Costs".into(),
    };
    let listed = apply(&mut w, table).unwrap();
    let costs = id_of!(Table, listed.created.unwrap());
    apply(&mut w, create(Some(&packing), "Shoes")).unwrap();
    row(&mut w, &costs);
    apply(&mut w, show_table(&trip, &costs)).unwrap();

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
fn restoring_a_page_keeps_who_reads_its_charts() {
    let (mut w, area, trip) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let total = chart(
        &mut w,
        &trip,
        ChartSource::Table(costs.clone()),
        ChartValue::Count,
    );
    let version = versions(&mut w, &trip)[0].clone();
    let sum = field(&mut w, &costs, "Sum", FieldKind::Formula);
    let set = formula_change(&costs, &sum, &format!("SUM({{{trip}.{total}}})"));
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
    apply(&mut w, show_table(&trip, &costs)).unwrap();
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
    let version = versions(&mut w, &trip).remove(0);
    let formula = "SUM(1, 2)".to_owned();
    let write = Mutation::EditSection {
        page: trip.clone(),
        block: note.clone(),
        edits: vec![
            letters(1, 0, "Costs  "),
            SectionEdit::Value { at: 7, formula },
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
    let (costs, name) = titled_table(&mut w, &area, "Costs");
    let row = row(&mut w, &costs);
    let writer = scribe(&mut w, Template::CanManage);
    let set = |text: &str| cell_change(&costs, &row, &name, Cell::Text(text.into()));
    section(&mut w, &trip, None, "First");
    section(&mut w, &trip, None, "Second");
    let changed = apply(&mut w, set("Hotel")).unwrap().action;
    w.revert(&owner(), &[changed]).unwrap();
    w.undo(&owner()).unwrap().unwrap();
    w.redo(&owner()).unwrap().unwrap();
    apply_as(&mut w, &writer, set("Train")).unwrap();
    assert_eq!(w.undo(&owner()), Err(Error::Conflict));
    for left in [1, 0] {
        let undone = w.undo(&owner()).unwrap().unwrap();
        assert_eq!(undone.left.notices.len(), left);
        assert_eq!(views_on(&mut w, &trip), left);
    }
}

#[test]
fn undo_passes_over_what_already_is_as_it_was() {
    let (mut w, area, trip) = private_page("Trip");
    let scribe = scribe(&mut w, liquid_core::Template::CanEdit);
    let (costs, name) = titled_table(&mut w, &area, "Costs");
    let hotel = row(&mut w, &costs);
    let (tent, hut) = (Cell::Text("Tent".into()), Cell::Text("Hut".into()));
    section(&mut w, &trip, None, "Pack");
    set_cell(&mut w, &costs, &hotel, &name, tent.clone());
    set_cell(&mut w, &costs, &hotel, &name, hut);
    let mutation = cell_change(&costs, &hotel, &name, tent.clone());
    apply_as(&mut w, &scribe, mutation).unwrap();
    assert_eq!(shown(&mut w, &costs), [[(name.clone(), tent.clone())]]);
    assert_eq!(w.undo(&owner()), Err(Error::Conflict));
    assert_eq!(shown(&mut w, &costs), [[(name, tent)]]);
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
    let version = apply(&mut w, show_table(&trip, &habits)).unwrap().action;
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
        apply_as(&mut self.w, &self.guest, mutation).unwrap()
    }

    fn writes(&mut self, page: &PageId, text: &str) {
        self.adds(new_section(page, text));
    }

    fn page(&mut self, area: &AreaId, parent: Option<&PageId>, title: &str) -> PageId {
        let create = new_page(area, parent, title);
        id_of!(Page, self.adds(create).created.unwrap())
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
    notices: Vec::new(),
    cells: 0,
    texts: 0,
    blocks: 0,
    hidden: 0,
    purged: 0,
    views: 0,
    app_views: 0,
    unnamed: false,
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
fn a_page_deleted_for_good_stays_gone_and_is_counted() {
    let (mut w, area, trip) = private_page("Trip");
    let create = new_page(&area, Some(&trip), "Shoes");
    let shoes = id_of!(Page, created(&mut w, create));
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
    let totals = id_of!(Table, made.created.unwrap());
    let total = field(&mut w, &totals, "Total", FieldKind::Formula);
    let reads = formula_change(&totals, &total, &format!("SUM({{{trip}.{spent}}})"));
    apply(&mut w, reads).unwrap();
    let hidden = w.revert(&owner(), &[made.action]).unwrap().action;
    let view = w.views(&trip, 0, 5).unwrap()[0].id.clone();
    let removed = apply(&mut w, remove_view(&trip, &view)).unwrap().action;
    w.revert(&owner(), &[hidden]).unwrap();
    w.revert(&owner(), &[removed]).unwrap();
    let chart = w.chart(&trip, &spent).unwrap().unwrap();
    assert_eq!(chart.used_by, [Used::Table(totals)]);
}

#[test]
fn a_page_put_back_under_a_deleted_page_keeps_its_subpages() {
    let (mut w, area, trip) = private_page("Trip");
    let under = |parent: &PageId, title: &str| new_page(&area, Some(parent), title);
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
        let add = new_section(&plan, text);
        apply(w, add).unwrap().action
    };
    let version = write(&mut w, "Before");
    let waits = Left {
        views: 1,
        ..NOTHING
    };
    let removed = apply(&mut w, remove_view(&plan, &view)).unwrap().action;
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
    let removed = apply(&mut w, remove_view(&plan, &view)).unwrap().action;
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
    let (costs, name) = titled_table(&mut g.w, &area, "Costs");
    let named = |text: &str| vec![(name.clone(), Cell::Text(text.into()))];
    let is = |g: &mut Guest, texts: &[&str]| {
        let cells: Vec<_> = texts.iter().map(|text| named(text)).collect();
        assert_eq!(shown(&mut g.w, &costs), cells);
    };
    let add = Mutation::AddRows {
        block: costs.clone(),
        rows: ["Hotel", "Train", "Museum"].map(named).to_vec(),
    };
    let rows = id_of!(Rows, apply(&mut g.w, add).unwrap().created.unwrap());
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
    let late = cell_change(&costs, &rows[1], &name, Cell::Text("Late".into()));
    g.adds(late);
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
    let set = |formula: &str| line_change(&page, &block, &line, plain_line("", formula));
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
    let source = id_of!(Source, added.created.unwrap());
    section(&mut g.w, &page, None, "Sum ");
    let text = g.w.views(&page, 0, 9).unwrap()[0].block.clone();
    let chart = chart_block(&mut g.w, &page);
    let from = ChartSource::Source(source.clone());
    apply(&mut g.w, set_chart(&page, &chart, from, ChartValue::Count)).unwrap();
    let value = SectionEdit::Value {
        at: 4,
        formula: format!("SUM({{{page}.{chart}}})"),
    };
    apply(&mut g.w, section_edit(&page, &text, value)).unwrap();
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
fn what_others_added_in_a_hidden_place_is_counted_once() {
    let (mut g, area, _) = Guest::new();
    let work = crate::common::area(&mut g.w, "Work");
    let plan = g.page(&work, None, "Plan");
    g.writes(&plan, "Milestones");
    for hidden in [2, 0] {
        assert_eq!(g.undone(), Left { hidden, ..NOTHING });
        assert_eq!(g.redone(), NOTHING);
    }

    let costs = table_in_area(&mut g.w, &area, "Costs");
    let name = g.w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let add = new_row(&costs, vec![(name, Cell::Text("Hotel".into()))]);
    let hotel = id_of!(Row, g.adds(add).created.unwrap());
    let page = g.w.row_page(&costs, &hotel).unwrap();
    g.writes(&page, "Breakfast");
    for hidden in [2, 0] {
        assert_eq!(g.undone(), Left { hidden, ..NOTHING });
        assert_eq!(g.redone(), NOTHING);
    }

    let hidden = Left {
        hidden: 1,
        ..NOTHING
    };
    let create = new_page(&area, None, "Packing");
    let made = apply(&mut g.w, create).unwrap();
    let packing = id_of!(Page, made.created.unwrap());
    g.writes(&packing, "Suitcase");
    let rename = rename_page(&packing, "Luggage");
    let renamed = g.adds(rename).action;
    g.w.revert(&owner(), &[renamed]).unwrap();
    assert_eq!(g.w.revert(&owner(), &[made.action]).unwrap().left, hidden);

    let bills = table_in_area(&mut g.w, &area, "Bills");
    let made = g.w.history(None, 1).unwrap()[0].id.clone();
    let added = g.adds(new_row(&bills, Vec::new())).action;
    g.w.revert(&owner(), &[added]).unwrap();
    g.undone();
    assert_eq!(g.w.revert(&owner(), &[made]).unwrap().left, hidden);
}

#[test]
fn a_view_that_waited_is_told_and_waits_only_while_its_table_is_gone() {
    let (mut w, plan, costs, view) = plan_with_costs();
    let removed = apply(&mut w, remove_view(&plan, &view)).unwrap().action;
    let gone = delete_table(&mut w, &costs);
    let back = w.revert(&owner(), &[removed]).unwrap().action;
    w.revert(&owner(), &[gone]).unwrap();
    w.revert(&owner(), &[back]).unwrap();

    let (mut w, plan, costs, view) = plan_with_costs();
    let removed = apply(&mut w, remove_view(&plan, &view)).unwrap().action;
    let gone = delete_table(&mut w, &costs);
    let waits = w.revert(&owner(), &[removed]).unwrap().action;
    let back = w.revert(&owner(), &[gone]).unwrap().action;
    w.revert(&owner(), &[waits]).unwrap();
    assert_eq!(w.revert(&owner(), &[back]).unwrap().left, NOTHING);

    let (mut w, plan, costs, view) = plan_with_costs();
    let removed = apply(&mut w, remove_view(&plan, &view)).unwrap().action;
    delete_table(&mut w, &costs);
    delete_page(&mut w, &plan);
    assert_eq!(w.revert(&owner(), &[removed]).unwrap().left, NOTHING);

    let (mut w, plan, costs, _) = plan_with_costs();
    let version = w.history(None, 1).unwrap()[0].id.clone();
    delete_table(&mut w, &costs);
    section(&mut w, &plan, None, "After");
    let restored = w.restore(&owner(), &plan, &version).unwrap().action;
    w.purge(&owner(), &Purge::Table(costs)).unwrap();
    assert_eq!(w.revert(&owner(), &[restored]).unwrap().left, NOTHING);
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
fn a_row_taken_back_or_removed_is_no_longer_found_when_its_page_shows_its_table() {
    let (mut g, area, _) = Guest::new();
    let (costs, name) = titled_table(&mut g.w, &area, "Costs");
    let add = new_row(&costs, vec![(name, Cell::Text("Hotel".into()))]);
    let row = id_of!(Row, apply(&mut g.w, add).unwrap().created.unwrap());
    let page = g.w.row_page(&costs, &row).unwrap();
    g.adds(show_table(&page, &costs));
    for _ in 0..2 {
        g.undone();
        assert_eq!(g.finds("Hotel"), 0);
        g.redone();
        assert_eq!(g.finds("Hotel"), 1);
    }
    let gone = remove_row(&mut g.w, &costs, &row);
    assert_eq!(g.finds("Hotel"), 0);
    g.w.revert(&owner(), &[gone]).unwrap();
    assert_eq!((g.finds("Hotel"), views_on(&mut g.w, &page)), (1, 1));
}

fn placed_view() -> (Workspace, PageId, BlockId, liquid_core::ActionId) {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let costs = table_in_area(&mut w, &area, "Costs");
    apply(
        &mut w,
        Mutation::MoveTable {
            block: costs.clone(),
            parent: Some(plan.clone()),
            place: Place::Last,
        },
    )
    .unwrap();
    let added = apply(&mut w, show_table(&plan, &costs)).unwrap().action;
    (w, plan, costs, added)
}

#[test]
fn a_view_whose_adding_is_taken_back_while_it_waits_does_not_return_with_its_table() {
    let (mut w, plan, costs, added) = placed_view();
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
    let (mut w, plan, costs, added) = placed_view();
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
    apply(&mut w, show_table(&plan, &table)).unwrap();
    delete_page(&mut w, &plan);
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
fn a_waiting_view_that_is_taken_back_no_longer_waits() {
    for made_again in [false, true] {
        let (mut w, area, _) = private_page("Trip");
        let plan = page(&mut w, &area, "Plan");
        let before = w.history(None, 1).unwrap()[0].id.clone();
        section(&mut w, &plan, None, "First");
        let costs = table_in_area(&mut w, &area, "Costs");
        let made = w.history(None, 1).unwrap()[0].id.clone();
        let added = apply(&mut w, show_table(&plan, &costs)).unwrap().action;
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
    let added = apply(&mut w, show_table(&plan, &habits)).unwrap().action;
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
    apply(&mut w, section_edit(&plan, &sum, value)).unwrap();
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
    let line = |label: &str| plain_line(label, "1");
    let set = line_change(&page, &block, &id, line("Rent"));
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

fn plan_with_costs() -> (Workspace, PageId, BlockId, ViewId) {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let (costs, view) = table(&mut w, &plan, "Costs");
    (w, plan, costs, view)
}
