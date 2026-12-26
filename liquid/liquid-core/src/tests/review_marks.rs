use std::collections::HashSet;

use super::wander::Wander;
use super::*;
use crate::database::{CELLS, ROWS};
use crate::model::{self, APP, BLOCK, BLOCKS, DELETED, PAGES, TABLE, VIEWS};
use crate::review::CHANGES_COMPARED;
use crate::review_text::{TEXTS_READ, Touched, read_twice};
use crate::revision_changes::{object, paths_of};
use crate::values::field_of;
use crate::{FieldId, Paragraph, ReviewMarks, RowId, SectionEdit, TextMark};

fn reviews(w: &mut Workspace<Flaky>) -> Result<Vec<Action>, Error> {
    let ids = w.store.review_ids()?;
    w.store.inner.actions(&ids)
}

fn computed(w: &mut Workspace<Flaky>, page: &PageId) -> Result<ReviewMarks, Error> {
    let mut documents = w.page_documents(page)?;
    documents.push(Document::Area(w.area_of(page)?));
    let own = w
        .row_of(page)?
        .map(|(table, row)| (Document::Table(table), row))
        .filter(|(table, _)| !documents.contains(table));
    documents.extend(own.iter().map(|(table, _)| table.clone()));
    let mut marks = ReviewMarks::default();
    let mut seen: HashSet<(&str, String, String, String)> = HashSet::new();
    for action in reviews(w)? {
        for (document, hash) in &action.changes {
            if !documents.contains(document) {
                continue;
            }
            let doc = w.doc(document)?;
            let change = doc.get_change_by_hash(hash).unwrap();
            let paths = paths_of(&crate::patch::of_change(doc, &change));
            let id = &action.id;
            let added: HashSet<(&str, &str)> = paths
                .iter()
                .filter_map(|path| match path.as_slice() {
                    [blocks, table, rows, row] if blocks == BLOCKS && rows == ROWS => {
                        Some((table.as_str(), row.as_str()))
                    }
                    _ => None,
                })
                .collect();
            for path in &paths {
                let path: Vec<&str> = path.iter().map(String::as_str).collect();
                match (document, path.as_slice()) {
                    (Document::Area(_), [PAGES, created])
                        if *created == page.as_str() && marks.created.is_none() =>
                    {
                        marks.created = Some(id.clone());
                    }
                    (Document::Page(_), [BLOCKS, block, ..])
                        if seen.insert((
                            "block",
                            block.to_string(),
                            String::new(),
                            String::new(),
                        )) =>
                    {
                        marks.blocks.push((BlockId::stored(block), id.clone()));
                    }
                    (Document::Page(_), [VIEWS, view, ..]) => {
                        let shown = model::live(doc, VIEWS, view).and_then(|entry| {
                            model::string(doc, &entry, BLOCK)
                                .or_else(|| model::string(doc, &entry, TABLE))
                                .or_else(|| model::string(doc, &entry, APP))
                        });
                        if let Some(block) = shown
                            && seen.insert(("block", block.clone(), String::new(), String::new()))
                        {
                            marks.blocks.push((BlockId::stored(&block), id.clone()));
                        }
                    }
                    (Document::Table(_), [BLOCKS, _, ROWS, row, ..])
                        if own.as_ref().is_some_and(|(table, own)| {
                            table == document && own.as_str() != *row
                        }) => {}
                    (Document::Table(_), [BLOCKS, table, ROWS, row, rest @ ..]) => {
                        let live = object(doc, &[BLOCKS, table, ROWS, row]).is_some();
                        let key = |kind, field: &str| {
                            (kind, table.to_string(), row.to_string(), field.to_string())
                        };
                        match rest {
                            [] | [DELETED] if !live => {
                                if seen.insert(key("removed", "")) {
                                    marks.removed.push((BlockId::stored(table), id.clone()));
                                }
                            }
                            [] => {
                                if seen.insert(key("row", "")) {
                                    marks.rows.push((
                                        BlockId::stored(table),
                                        RowId::stored(row),
                                        id.clone(),
                                    ));
                                }
                            }
                            [CELLS, field, ..]
                                if !added.contains(&(*table, *row))
                                    && seen.insert(key("cell", field_of(field))) =>
                            {
                                marks.cells.push((
                                    BlockId::stored(table),
                                    RowId::stored(row),
                                    FieldId::stored(field_of(field)),
                                    id.clone(),
                                ));
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(marks)
}

#[test]
fn review_marks_stay_what_computing_them_from_all_changes_gives() {
    let mut wandered = 0;
    let mut marked = 0;
    let mut seeds = 0..60;
    while (seeds.start < 12 || wandered < 7)
        && let Some(seed) = seeds.next()
    {
        let mut wander = Wander::writing(seed);
        for _ in 0..200 {
            wander.step();
            for page in wander.known.pages.clone() {
                let marks = wander.here.review_marks(&page);
                marked += usize::from(marks.as_ref().is_ok_and(|marks| !marks.rows.is_empty()));
                assert_eq!(marks, computed(&mut wander.here, &page), "seed {seed}");
            }
            let pending = wander.here.to_review();
            wander.here.reviewed = crate::review::Reviewed::default();
            assert_eq!(pending, wander.here.to_review(), "seed {seed}");
        }
        wandered += usize::from(wander.went_everywhere());
    }
    assert!(wandered > 6 && marked > 100, "{wandered} {marked}");
}

#[test]
fn a_page_with_many_changes_to_review_compares_only_the_new_ones() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let table = commands::table_on(&mut workspace, &page, "Costs");
    let scribe = commands::agent(&mut workspace, Template::CanEdit.id());
    let add = |workspace: &mut Workspace<Flaky>| {
        let request = Request {
            actor: scribe.clone(),
            origin: Origin::Cli,
            mutation: Mutation::AddRow {
                block: table.clone(),
                place: Place::Last,
                cells: Vec::new(),
            },
        };
        workspace.apply(request).unwrap();
    };
    let read = |workspace: &mut Workspace<Flaky>| {
        workspace.store.actions_read = 0;
        CHANGES_COMPARED.set(0);
        let rows = workspace.review_marks(&page).unwrap().rows.len();
        workspace.to_review().unwrap();
        let actions_read = workspace.store.actions_read;
        assert!(!workspace.changes_to_review(&page).unwrap().is_empty());
        (rows, actions_read, CHANGES_COMPARED.get())
    };
    for _ in 0..30 {
        add(&mut workspace);
    }
    assert_eq!(read(&mut workspace), (30, 30, 30));
    add(&mut workspace);
    assert_eq!(read(&mut workspace), (31, 1, 1));
    assert_eq!(read(&mut workspace), (31, 0, 0));
}

fn told(touched: &[Touched]) -> Vec<impl PartialEq + std::fmt::Debug + use<>> {
    let side = |side: &Option<Paragraph>| {
        let side = side.as_ref();
        side.map(|one| {
            let is_value = |mark: &&TextMark| matches!(mark, TextMark::Value { .. });
            let runs = one.runs.iter();
            let values = runs.flat_map(|run| run.marks.iter().filter(is_value));
            let values: Vec<TextMark> = values.cloned().collect();
            (one.id.clone(), one.style, one.indent, one.text(), values)
        })
    };
    let told = touched.iter();
    told.map(|one| (side(&one.was), side(&one.now), one.under.clone()))
        .collect()
}

#[test]
fn texts_carried_along_are_told_as_texts_read_at_every_change() {
    let (mut carried, mut read) = (0, 0);
    for seed in 100..140 {
        let mut wander = Wander::writing(seed);
        for _ in 0..12 {
            for _ in 0..15 {
                wander.step();
            }
            let here = &mut wander.here;
            let mut replays = std::collections::HashMap::new();
            for action in reviews(here).unwrap().iter().rev() {
                for (document, hash) in &action.changes {
                    if !matches!(document, Document::Page(_)) {
                        continue;
                    }
                    here.reviewed.texts.clear();
                    TEXTS_READ.set(0);
                    let found = here.touched_text(document, hash, &mut replays).unwrap();
                    let texts_read = TEXTS_READ.get();
                    let Some(found) = found else {
                        continue;
                    };
                    let before = here.compared(document, hash).unwrap().before.clone();
                    let doc = here.doc(document).unwrap();
                    let blocks = model::top(doc, BLOCKS).unwrap();
                    for block in doc.keys(&blocks).collect::<Vec<_>>() {
                        let block = BlockId::stored(&block);
                        let expected = read_twice(doc, &block, &before, hash);
                        let expected = expected.unwrap_or_default();
                        let mut touched = found.iter().filter(|(known, _)| *known == block);
                        let touched = touched.next().map(|(_, touched)| touched.as_slice());
                        let touched = touched.unwrap_or_default();
                        assert_eq!(told(touched), told(&expected), "seed {seed}");
                        match texts_read {
                            _ if touched.is_empty() => {}
                            0 => carried += 1,
                            _ => read += 1,
                        }
                    }
                }
            }
        }
    }
    assert!(carried > 300 && read > 5, "{carried} {read}");
}

fn texted(count: usize) -> (Workspace<Flaky>, PageId, BlockId) {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let (block, _) = add_text(&mut w, &page, None, &"word ".repeat(count));
    (w, page, block)
}

#[test]
fn a_long_text_is_carried_along_in_steps_that_grow_with_its_length() {
    let steps = |count: usize| {
        let (mut w, page, block) = texted(count);
        let paste = Mutation::EditSection {
            page: page.clone(),
            block,
            edits: vec![SectionEdit::Splice {
                at: 1,
                delete: 0,
                insert: "more ".repeat(count),
            }],
        };
        apply(&mut w, paste).unwrap();
        let changes = w.store.inner.history(None, 2).unwrap();
        let document = Document::Page(page);
        let mut replays = std::collections::HashMap::new();
        let mut last = 0;
        for change in changes.iter().rev() {
            let hash = change.changes[0].1;
            let (found, steps) = work_of(|| w.touched_text(&document, &hash, &mut replays));
            assert_eq!(found.unwrap().unwrap().len(), 1);
            last = steps;
        }
        last
    };
    let (short, long) = (steps(40), steps(400));
    assert!(short > 200 && long < short * 11, "{short} {long}");
}

#[test]
fn a_line_with_many_rows_is_told_in_steps_that_grow_with_their_number() {
    let steps = |count: usize| {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut w);
        let table = commands::table_on(&mut w, &page, "Costs");
        let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let scribe = commands::agent(&mut w, Template::CanEdit.id());
        for _ in 0..count {
            let add = Mutation::AddRow {
                block: table.clone(),
                place: Place::Last,
                cells: vec![(name.clone(), crate::Cell::Text("Rent".into()))],
            };
            let request = Request {
                actor: scribe.clone(),
                origin: Origin::Cli,
                mutation: add,
            };
            w.apply(request).unwrap();
        }
        let (told, steps) = work_of(|| w.changes_to_review(&page));
        assert_eq!(told.unwrap()[0].lines.len(), 1);
        steps
    };
    let (few, many) = (steps(20), steps(200));
    assert!(few > 20 && many < few * 11, "{few} {many}");
}

#[test]
fn what_people_used_is_read_once_and_then_only_the_new() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let table = commands::table_on(&mut w, &page, "Costs");
    let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
    let add = |cells| Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells,
    };
    for _ in 0..30 {
        apply(&mut w, add(Vec::new())).unwrap();
    }
    let scribe = commands::agent(&mut w, Template::CanEdit.id());
    let request = Request {
        actor: scribe,
        origin: Origin::Cli,
        mutation: add(vec![(name, crate::Cell::Text("Rent".into()))]),
    };
    let added = [w.apply(request).unwrap().action];
    let read = |w: &mut Workspace<Flaky>| {
        let (work, steps) = work_of(|| w.work_reverted_with(&added));
        assert_eq!(work.unwrap(), None);
        steps
    };
    assert!(read(&mut w) > 0);
    assert_eq!(read(&mut w), 0);
    for _ in 0..3 {
        apply(&mut w, add(Vec::new())).unwrap();
    }
    assert_eq!(read(&mut w), 3);
}

#[test]
fn a_change_that_made_nothing_reads_nobodys_changes() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut w);
    let table = commands::table_on(&mut w, &page, "Costs");
    let field = w.database(&table).unwrap().unwrap().fields[0].id.clone();
    let add = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let Created::Row(row) = created(&mut w, add.clone()) else {
        panic!("a row")
    };
    let scribe = commands::agent(&mut w, Template::CanEdit.id());
    let set = Mutation::SetCell {
        block: table,
        row,
        field,
        value: crate::Cell::Text("Rent".into()),
    };
    let request = Request {
        actor: scribe,
        origin: Origin::Cli,
        mutation: set,
    };
    let set = [w.apply(request).unwrap().action];
    for _ in 0..9 {
        apply(&mut w, add.clone()).unwrap();
    }
    let (work, steps) = work_of(|| w.work_reverted_with(&set));
    assert_eq!((work.unwrap(), steps), (None, 0));
}
