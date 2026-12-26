use std::collections::{HashMap, HashSet};

use super::wander::Wander;
use super::*;
use crate::revision::Known;
use crate::revision::together;
use crate::{EntryQuery, Operation, ReviewState, SAVE_POINT_GAP_MS, Write};

fn renames(action: &Action, page: &PageId, known: &HashMap<ActionId, Action>) -> bool {
    match &action.operation {
        Operation::Mutation(Mutation::RenamePage { page: renamed, .. }) => renamed == page,
        Operation::Revert { reverted, .. } => {
            let area = |(document, _): &(Document, _)| matches!(document, Document::Area(_));
            action.changes.iter().any(area)
                && reverted.iter().any(|id| renames(&known[id], page, known))
        }
        _ => false,
    }
}

type Told = (Vec<ActionId>, String, bool, Option<ReviewState>);

fn unknown() -> PageId {
    PageId::stored("unknown")
}

fn computed(
    w: &mut Workspace<Flaky>,
    query: &EntryQuery,
    all: &[Action],
) -> Result<(Vec<Told>, bool), Error> {
    let documents = match &query.page {
        Some(page) if *page == unknown() => return Err(Error::NotFound),
        Some(page) => Some(w.page_documents(page)?),
        None => None,
    };
    let mut undone: HashSet<&ActionId> = HashSet::new();
    let mut kept: HashMap<&ActionId, &Actor> = HashMap::new();
    for action in all {
        match &action.operation {
            Operation::Revert { reverted, .. } if !undone.contains(&action.id) => {
                undone.extend(reverted);
            }
            Operation::Keep { kept: ids } => kept.extend(ids.iter().map(|id| (id, &action.actor))),
            _ => {}
        }
    }
    let known: HashMap<ActionId, Action> = all
        .iter()
        .map(|action| (action.id.clone(), action.clone()))
        .collect();
    let titles = w.page_titles().unwrap();
    let page = query
        .page
        .as_ref()
        .filter(|page| w.page_lives(page).unwrap());
    let pending = w.store.review_ids().unwrap();
    let mut told: Vec<Told> = Vec::new();
    let mut newer: Option<&Action> = None;
    let since = query.before.as_ref().map_or(0, |before| {
        1 + all.iter().position(|action| action.id == *before).unwrap()
    });
    for action in &all[since..] {
        let on_page = documents.as_ref().is_none_or(|documents| {
            let mut changed = action.changes.iter();
            changed.any(|(document, _)| documents.contains(document))
        }) || page.is_some_and(|page| renames(action, page, &known));
        let by_agent = !matches!(action.actor, Actor::Person(_));
        if !on_page || query.agents && !by_agent || query.to_review && !pending.contains(&action.id)
        {
            continue;
        }
        let id = &action.id;
        let waits = pending.contains(id).then_some(ReviewState::ToReview);
        let joins = newer.is_some_and(|newer| {
            together(newer, action) && undone.contains(&newer.id) == undone.contains(id)
        });
        newer = Some(action);
        if joins && let Some(entry) = told.last_mut() {
            entry.0.push(id.clone());
            entry.3 = waits.or(entry.3.take());
            continue;
        }
        if told.len() == query.limit {
            return Ok((told, true));
        }
        let review = waits.or_else(|| kept.get(id).map(|by| ReviewState::Kept((*by).clone())));
        told.push((
            vec![id.clone()],
            w.title(
                &crate::Permission::Owner,
                &action.operation,
                &titles,
                &mut Known::of(&known),
            ),
            undone.contains(id),
            review,
        ));
    }
    Ok((told, false))
}

#[test]
fn the_history_tells_what_reading_all_of_it_tells() {
    let mut wandered = 0;
    let (mut undone, mut kept, mut cut, mut refused) = (0, 0, 0, 0);
    let mut seeds = 100..160;
    while (seeds.start < 110 || wandered < 5)
        && let Some(seed) = seeds.next()
    {
        let mut wander = Wander::new(seed);
        for step in 0..150 {
            wander.step();
            let all = wander.here.store.inner.history(None, usize::MAX).unwrap();
            let query = EntryQuery {
                page: match step % 20 {
                    19 => Some(unknown()),
                    _ => wander.dice.one_of(&wander.known.pages).cloned(),
                },
                actor: None,
                origin: None,
                before: wander.dice.one_of(&all).map(|action| action.id.clone()),
                block: None,
                agents: wander.dice.below(4) == 0,
                to_review: wander.dice.below(4) == 0,
                limit: [1, 3, 50][wander.dice.below(3)],
            };
            let query = match wander.dice.below(3) {
                0 => query,
                1 => EntryQuery {
                    page: None,
                    ..query
                },
                _ => EntryQuery {
                    before: None,
                    ..query
                },
            };
            let found = wander.here.entries(&query).map(|found| {
                let told = found.entries.into_iter();
                let told =
                    told.map(|entry| (entry.actions, entry.title, entry.undone, entry.review));
                (told.collect::<Vec<Told>>(), found.more)
            });
            let expected = computed(&mut wander.here, &query, &all);
            assert_eq!(found, expected, "seed {seed} {query:?}");
            refused += usize::from(found == Err(Error::NotFound));
            let Ok((told, more)) = found else {
                continue;
            };
            cut += usize::from(more);
            undone += told.iter().filter(|entry| entry.2).count();
            kept += told
                .iter()
                .filter(|entry| matches!(entry.3, Some(ReviewState::Kept(_))))
                .count();
        }
        wandered += usize::from(wander.went_everywhere());
    }
    assert!(
        wandered > 4 && undone > 100 && kept > 20 && cut > 100 && refused > 0,
        "{wandered} {undone} {kept} {cut} {refused}"
    );
}

#[test]
fn who_edited_an_old_page_last_is_told_without_the_changes_since() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (_, other) = new_page(&mut workspace);
    let rename = |page: &PageId, title: String| Mutation::RenamePage {
        page: page.clone(),
        title,
    };
    let add = Mutation::AddSection {
        id: None,
        page: page.clone(),
        after: None,
        text: "Five days".into(),
    };
    let last = apply(&mut workspace, add).unwrap();
    for number in 0..300 {
        apply(&mut workspace, rename(&other, format!("Trip {number}"))).unwrap();
    }
    workspace.store.actions_read = 0;
    let query = EntryQuery {
        page: Some(page.clone()),
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 1,
    };
    let entries = workspace.entries(&query).unwrap().entries;
    assert_eq!(entries[0].actions, [last.action]);
    assert!(workspace.store.actions_read < 10);
}

#[test]
fn an_earlier_version_reads_the_same_history_however_much_was_changed_since() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let add = Mutation::AddSection {
        id: None,
        page: page.clone(),
        after: None,
        text: "Plan".into(),
    };
    let Created::Block { block, .. } = created(&mut workspace, add) else {
        panic!("a Section")
    };
    let mut holder = commands::table_on(&mut workspace, &page, "Level 0");
    for level in 1..5 {
        let elsewhere = commands::page_in(&mut workspace, &area, "Elsewhere");
        let name = format!("Level {level}");
        let table = commands::table_on(&mut workspace, &elsewhere, &name);
        let add = Mutation::AddField {
            block: holder.clone(),
            place: Place::Last,
            name: "Next".into(),
            kind: FieldKind::Link,
        };
        let Created::Field(field) = created(&mut workspace, add) else {
            panic!("a field")
        };
        let to = Mutation::SetFieldLink {
            block: holder,
            field,
            table: Some(table.clone()),
        };
        apply(&mut workspace, to).unwrap();
        holder = table;
    }
    let then = workspace.history(None, 1).unwrap()[0].id.clone();
    let read = |workspace: &mut Workspace<Flaky>| {
        workspace.store.actions_read = 0;
        let documents = workspace.version_documents(&page, &then).unwrap();
        assert!(
            documents
                .iter()
                .any(|(document, _)| *document == Document::Table(holder.clone()))
        );
        workspace.store.actions_read
    };
    let before = read(&mut workspace);
    for _ in 0..200 {
        let edit = Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![crate::SectionEdit::Splice {
                at: 1,
                delete: 0,
                insert: "x".into(),
            }],
        };
        apply(&mut workspace, edit).unwrap();
    }
    assert_eq!(read(&mut workspace), before);
}

#[test]
fn a_change_the_document_does_not_have_is_refused_also_beside_the_newest() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    add_text(&mut workspace, &page, None, "Five days");
    let doc = workspace.doc(&Document::Page(page)).unwrap();
    let mut heads = crate::root_map::heads(doc);
    assert!(crate::model::earlier(doc, &heads).is_ok());
    heads.push(automerge::ChangeHash([7; 32]));
    assert!(crate::model::earlier(doc, &heads).is_err());
}

#[test]
fn a_version_is_shown_without_reading_what_changed_before_it() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    for number in 0..300 {
        let rename = Mutation::RenamePage {
            page: page.clone(),
            title: format!("Trip {number}"),
        };
        apply(&mut workspace, rename).unwrap();
    }
    let (_, view) = add_text(&mut workspace, &page, None, "Five days");
    let newest = workspace.history(None, 1).unwrap().remove(0).id;
    add_text(&mut workspace, &page, Some(view), "Six days");
    workspace.store.actions_read = 0;
    let mut then = workspace.preview(&page, &newest).unwrap();
    let marks = workspace.version_marks(&page, &newest).unwrap();
    assert_eq!(then.views(&page, 0, 9).unwrap().len(), 1);
    assert_eq!(marks.leaving, 1);
    assert!(then.store.index_entries().is_empty());
    assert!(workspace.store.actions_read < 20);
}

#[test]
fn the_versions_of_a_page_are_the_same_whatever_a_step_reads() {
    let owner = PersonId::new("benni");
    let mut workspace = Workspace::create(owner.clone(), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (_, other) = new_page(&mut workspace);
    for number in 0..12 {
        add_text(&mut workspace, &page, None, &format!("Day {number}"));
        add_text(&mut workspace, &other, None, "Elsewhere");
    }
    let mut written = workspace.history(None, 24).unwrap();
    let shown = Document::Page(page.clone());
    written.retain(|action| action.changes.iter().any(|(changed, _)| *changed == shown));
    written.reverse();
    let minute = 60_000;
    let guest = Actor::Person(PersonId::new("guest"));
    for (number, action) in written.iter_mut().enumerate() {
        action.at = number as i64 * minute + if number >= 9 { SAVE_POINT_GAP_MS } else { 0 };
        if (4..7).contains(&number) {
            action.actor = guest.clone();
        }
    }
    let mut marker = written[0].clone();
    (marker.id, marker.changes) = (ActionId::new().unwrap(), Vec::new());
    let rewritten = Commit {
        action: &marker,
        writes: Vec::new(),
        redact: written.clone(),
        index: Vec::new(),
    };
    workspace.store.commit(&rewritten).unwrap();

    let all = workspace.versions(&page).unwrap();
    let newest: Vec<_> = all
        .iter()
        .take(4)
        .map(|version| (version.after.clone(), version.save_point))
        .collect();
    let at = |number: usize, save_point| (written[number].id.clone(), save_point);
    assert_eq!(
        newest,
        [at(11, false), at(8, true), at(6, false), at(3, false)]
    );

    for step in 1..20 {
        let mut walk = workspace.walk_versions(&page).unwrap();
        let mut found = Vec::new();
        while !walk.ended() {
            assert_eq!(workspace.next_versions(&mut walk, 0).unwrap(), []);
            workspace.store.actions_read = 0;
            found.extend(workspace.next_versions(&mut walk, step).unwrap());
            assert!(workspace.store.actions_read <= step);
        }
        assert_eq!(found, all, "{step} Actions a step");
    }
}

#[test]
fn a_page_with_a_busy_table_shows_versions_at_the_first_step() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let (_, other) = new_page(&mut workspace);
    let table = new_table(&mut workspace, &area, "Costs");
    let add = |workspace: &mut Workspace<Flaky>, count: usize| {
        for _ in 0..count {
            let row = Mutation::AddRow {
                block: table.clone(),
                place: crate::Place::Last,
                cells: Vec::new(),
            };
            apply(workspace, row).unwrap();
        }
    };
    add(&mut workspace, 9);
    for shown in [&page, &other] {
        let show = Mutation::AddTableView {
            page: shown.clone(),
            after: None,
            table: table.clone(),
            title: String::new(),
            tabs: Vec::new(),
        };
        apply(&mut workspace, show).unwrap();
    }
    add(&mut workspace, 9);

    for shown in [&page, &other] {
        let all = workspace.versions(shown).unwrap();
        assert!(!all.is_empty());
        for step in 1..20 {
            let mut walk = workspace.walk_versions(shown).unwrap();
            let mut found = workspace.next_versions(&mut walk, step).unwrap();
            assert_eq!(found, all[..1], "{step} Actions a step");
            workspace.store.history_failing = true;
            assert!(walk.ended() || workspace.next_versions(&mut walk, step).is_err());
            workspace.store.history_failing = false;
            while !walk.ended() {
                found.extend(workspace.next_versions(&mut walk, step).unwrap());
            }
            assert_eq!(found, all, "{step} Actions a step");
        }
    }
}

struct OnTwoDevices {
    w: Workspace<MemoryStore>,
    page: PageId,
}

impl OnTwoDevices {
    fn new(seed: &mut u64) -> Self {
        let owner = PersonId::new("benni");
        let mut w = Workspace::create(owner, Flaky::default()).unwrap();
        let (area, home) = new_page(&mut w);
        let table = new_table(&mut w, &area, "Costs");
        let field = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let rows = (0..4).map(|_| Vec::new()).collect();
        let add = Mutation::AddRows {
            block: table.clone(),
            rows,
        };
        let Created::Rows(rows) = created(&mut w, add) else {
            panic!("rows")
        };
        let page = w.row_page(&table, &rows[0]).unwrap();
        if below(seed, 4) == 0 {
            let show = Mutation::AddTableView {
                page: page.clone(),
                after: None,
                table: table.clone(),
                title: String::new(),
                tabs: Vec::new(),
            };
            apply(&mut w, show).unwrap();
        }
        let start = w.into_store().inner;
        let devices = [0, 1].map(|_| {
            let mut w = Workspace::open(start.clone()).unwrap();
            for step in 0..30 {
                let row = rows[below(seed, 9).saturating_sub(5)].clone();
                let block = table.clone();
                let owner = Actor::Person(PersonId::new("benni"));
                let change = match below(seed, 12) {
                    0..6 => Mutation::SetCell {
                        block,
                        row,
                        field: field.clone(),
                        value: crate::Cell::Text(format!("{step}")),
                    },
                    6 => Mutation::AddRow {
                        block,
                        place: crate::Place::Last,
                        cells: Vec::new(),
                    },
                    7 => Mutation::RemoveRow { block, row },
                    8 => {
                        w.undo(&owner).ok();
                        continue;
                    }
                    9 => Mutation::RenamePage {
                        page: home.clone(),
                        title: format!("{step}"),
                    },
                    _ => Mutation::AddSection {
                        id: None,
                        page: page.clone(),
                        after: None,
                        text: format!("{step}"),
                    },
                };
                w.apply(Request {
                    actor: owner,
                    origin: Origin::Ui,
                    mutation: change,
                })
                .ok();
            }
            w.into_store()
        });
        Self {
            w: Workspace::open(interleaved(start, devices, seed)).unwrap(),
            page,
        }
    }
}

pub(super) fn versions_asking<S: Store>(
    w: &mut Workspace<S>,
    page: &PageId,
    asks_always: bool,
) -> (Vec<crate::Version>, usize) {
    let mut walk = w.walk_versions(page).unwrap();
    walk.asks_always = asks_always;
    let mut found = Vec::new();
    while !walk.ended() {
        found.extend(w.next_versions(&mut walk, 7).unwrap());
    }
    (found, walk.asked)
}

fn below(seed: &mut u64, most: usize) -> usize {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 16) as usize % most
}

fn interleaved(start: MemoryStore, devices: [MemoryStore; 2], seed: &mut u64) -> MemoryStore {
    let mut merged = start.clone();
    let known = merged.history(None, usize::MAX).unwrap().len();
    let mut actions = devices.map(|mut device| {
        let mut made = device.history(None, usize::MAX).unwrap();
        made.truncate(made.len() - known);
        let changes = made.iter().flat_map(|action| &action.changes);
        let documents: HashSet<Document> = changes.map(|(document, _)| document.clone()).collect();
        for document in documents {
            let old = start.clone().chunks(&document).unwrap().len();
            let new = device.chunks(&document).unwrap().split_off(old);
            let append = |chunk| Write::Append {
                document: document.clone(),
                chunk,
            };
            let writes: Vec<Write> = new.into_iter().map(append).collect();
            merged.migrate(&writes).unwrap();
        }
        made
    });
    let mut at = 0;
    while let [Some(_), _] | [_, Some(_)] = actions.each_ref().map(|left| left.last()) {
        let next = below(seed, 2);
        let Some(mut action) = actions[next].pop() else {
            continue;
        };
        at += 1;
        action.at = at * [1_000, SAVE_POINT_GAP_MS][below(seed, 2)];
        let commit = Commit {
            action: &action,
            writes: Vec::new(),
            redact: Vec::new(),
            index: Vec::new(),
        };
        merged.commit(&commit).unwrap();
    }
    merged
}

#[test]
fn versions_on_two_devices_are_the_same_when_only_waiting_steps_ask_for_the_row() {
    let mut asked = [0, 0];
    let mut compared = 0;
    for seed in 1..40 {
        let mut both = OnTwoDevices::new(&mut (seed * 0x9E37_79B9));
        if both.w.walk_versions(&both.page).is_err() {
            continue;
        }
        let (some, few) = versions_asking(&mut both.w, &both.page, false);
        let (all, many) = versions_asking(&mut both.w, &both.page, true);
        assert_eq!(some, all, "seed {seed}");
        asked = [asked[0] + few, asked[1] + many];
        compared += 1;
    }
    assert!(compared > 10, "{compared}");
    assert!(asked[0] < asked[1], "{asked:?}");
}

#[test]
fn edits_of_other_rows_ask_nothing_about_the_row_of_a_page() {
    let owner = PersonId::new("benni");
    let mut w = Workspace::create(owner, MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut w);
    let table = new_table(&mut w, &area, "Costs");
    let field = w.database(&table).unwrap().unwrap().fields[0].id.clone();
    let add = Mutation::AddRows {
        block: table.clone(),
        rows: vec![Vec::new(); 2],
    };
    let Created::Rows(rows) = created(&mut w, add) else {
        panic!("rows")
    };
    let page = w.row_page(&table, &rows[0]).unwrap();
    for step in 0..300 {
        let edit = Mutation::SetCell {
            block: table.clone(),
            row: rows[usize::from(step % 100 != 0)].clone(),
            field: field.clone(),
            value: crate::Cell::Text(format!("{step}")),
        };
        apply(&mut w, edit).unwrap();
    }
    let (some, few) = versions_asking(&mut w, &page, false);
    let (all, many) = versions_asking(&mut w, &page, true);
    assert_eq!(some, all);
    assert!(few <= 5 && many >= 300, "{few} of {many}");
}
