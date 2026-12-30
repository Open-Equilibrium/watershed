use super::*;
use crate::sort_key::{Ordered, compare};
use crate::{Cell, RowId, SectionEdit};

pub(super) struct Dice(pub(super) u64);

impl Dice {
    pub(super) fn below(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }

    pub(super) fn one_of<'a, T>(&mut self, all: &'a [T]) -> Option<&'a T> {
        (!all.is_empty()).then(|| &all[self.below(all.len())])
    }
}

#[derive(Clone)]
pub(super) struct Known {
    pub(super) pages: Vec<PageId>,
    pub(super) tables: Vec<BlockId>,
    pub(super) area: AreaId,
    pub(super) scribe: Actor,
    writes: bool,
}

#[derive(Debug, Default)]
struct Done {
    again: usize,
    merged: usize,
    undone: usize,
    redone: usize,
    restored: usize,
    kept: usize,
    purged: usize,
}

pub(super) struct Wander {
    pub(super) here: Workspace<Flaky>,
    pub(super) dice: Dice,
    pub(super) known: Known,
    done: Done,
}

pub(super) fn person() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

fn labels(workspace: &mut Workspace<Flaky>, table: &BlockId) {
    let add = Mutation::AddField {
        block: table.clone(),
        place: Place::Last,
        name: "Labels".into(),
        kind: FieldKind::Select,
    };
    let Created::Field(field) = created(workspace, add) else {
        panic!("a field")
    };
    for name in ["Home", "Work", "Food"] {
        let add = Mutation::AddOption {
            block: table.clone(),
            field: field.clone(),
            name: name.into(),
            color: 0,
        };
        apply(workspace, add).unwrap();
    }
    let several = Mutation::SetFieldSeveral {
        block: table.clone(),
        field,
        several: true,
        rest: None,
    };
    apply(workspace, several).unwrap();
}

impl Wander {
    pub(super) fn new(seed: u64) -> Self {
        let mut here = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (area, page) = new_page(&mut here);
        let other = commands::page_in(&mut here, &area, "Porto");
        let table = commands::table_on(&mut here, &page, "Costs");
        labels(&mut here, &table);
        let scribe = commands::agent(&mut here, Template::CanManage.id());
        Self {
            here,
            dice: Dice(seed),
            known: Known {
                pages: vec![page, other],
                tables: vec![table],
                area,
                scribe,
                writes: false,
            },
            done: Done::default(),
        }
    }

    pub(super) fn writing(seed: u64) -> Self {
        let mut wander = Self::new(seed);
        wander.known.writes = true;
        wander
    }

    pub(super) fn went_everywhere(&self) -> bool {
        let done = &self.done;
        [
            done.again,
            done.merged,
            done.undone,
            done.redone,
            done.restored,
            done.kept,
            done.purged,
        ]
        .iter()
        .all(|times| *times > 0)
    }

    pub(super) fn step(&mut self) {
        let recent = self.here.store.inner.history(None, 25).unwrap();
        let recent: Vec<ActionId> = recent.into_iter().map(|action| action.id).collect();
        let mut some: Vec<ActionId> = Vec::new();
        for _ in 0..=self.dice.below(3) {
            let id = self.dice.one_of(&recent).unwrap();
            if !some.contains(id) {
                some.push(id.clone());
            }
        }
        let (here, dice, known, done) = (
            &mut self.here,
            &mut self.dice,
            &mut self.known,
            &mut self.done,
        );
        match dice.below(20) {
            0 | 1 => done.undone += usize::from(matches!(here.undo(&person()), Ok(Some(_)))),
            2 => done.redone += usize::from(matches!(here.redo(&person()), Ok(Some(_)))),
            3 | 4 => done.undone += usize::from(here.revert(&person(), &some).is_ok()),
            5 => {
                let page = dice.one_of(&known.pages).unwrap();
                let restored = here.restore(&person(), page, &some[0]);
                done.restored += usize::from(restored.is_ok());
            }
            6 => {
                let pending = here.store.review_ids().unwrap();
                some.extend(dice.one_of(&pending).cloned());
                done.kept += usize::from(here.keep(&person(), &some).is_ok());
            }
            7 if dice.below(4) == 0 => {
                let target = match dice.below(2) {
                    0 => Purge::Page(dice.one_of(&known.pages).unwrap().clone()),
                    _ => Purge::Table(dice.one_of(&known.tables).unwrap().clone()),
                };
                done.purged += usize::from(here.purge(&person(), &target).is_ok());
            }
            8 => {
                self.merge();
                self.done.merged += 1;
            }
            9 => done.again += known.change_again(here, dice),
            _ => known.change(here, dice),
        }
    }

    fn merge(&mut self) {
        let base = self.here.store.inner.clone();
        let mut there = Workspace::open(Flaky {
            inner: base.clone(),
            ..Flaky::default()
        })
        .unwrap();
        let mut elsewhere = self.known.clone();
        for _ in 0..4 {
            elsewhere.change(&mut there, &mut self.dice);
            self.known.change(&mut self.here, &mut self.dice);
        }
        let known = &mut self.known;
        elsewhere.pages.retain(|page| !known.pages.contains(page));
        known.pages.append(&mut elsewhere.pages);
        elsewhere
            .tables
            .retain(|table| !known.tables.contains(table));
        known.tables.append(&mut elsewhere.tables);
        joined_by(&mut self.here, &mut there, base);
    }
}

pub(super) fn joined_by(
    here: &mut Workspace<Flaky>,
    there: &mut Workspace<Flaky>,
    mut base: MemoryStore,
) {
    let mut sent = std::collections::HashSet::new();
    let mut new = there.store.inner.history(None, usize::MAX).unwrap();
    new.retain(|action| base.action(&action.id).unwrap().is_none());
    for action in new.iter().rev() {
        let mut writes = Vec::new();
        for (document, _) in &action.changes {
            if !sent.insert(document) {
                continue;
            }
            let had = base.chunks(document).unwrap().len();
            let has = there.store.inner.chunks(document).unwrap();
            writes.extend(has.into_iter().skip(had).map(|chunk| crate::Write::Append {
                document: document.clone(),
                chunk,
            }));
        }
        let commit = Commit {
            action,
            writes,
            index: Vec::new(),
            redact: Vec::new(),
        };
        here.store.commit(&commit).unwrap();
    }
    here.docs.clear();
}

impl Known {
    pub(super) fn change(&mut self, workspace: &mut Workspace<Flaky>, dice: &mut Dice) {
        let Some(mutation) = change(workspace, dice, self) else {
            return;
        };
        let table = matches!(mutation, Mutation::AddDatabaseBlock { .. });
        let request = Request {
            actor: [person(), self.scribe.clone()][dice.below(2)].clone(),
            origin: Origin::Ui,
            mutation: mutation.clone(),
        };
        let created = workspace.apply(request).map(|applied| applied.created);
        if let Ok(created) = &created {
            assert!(
                stands_below(workspace, &mutation, created.as_ref()),
                "{mutation:?}"
            );
        }
        match created {
            Ok(Some(Created::Page(page))) => self.pages.push(page),
            Ok(Some(Created::Block { block, .. })) if table => self.tables.push(block),
            _ => {}
        }
    }

    fn change_again(&self, workspace: &mut Workspace<Flaky>, dice: &mut Dice) -> usize {
        let page = dice.one_of(&self.pages).unwrap();
        let views = workspace.views(page, 0, 50).unwrap_or_default();
        let Some(view) = dice.one_of(&views) else {
            return 0;
        };
        let (start, end, bold) = (1, 2 + dice.below(2), dice.below(3) > 0);
        let mark = crate::TextMark::Bold;
        let marked = [
            SectionEdit::Mark {
                start,
                end,
                mark: mark.clone(),
            },
            SectionEdit::Unmark { start, end, mark },
        ];
        let mut done = 0;
        for at in 0..8 + dice.below(20) {
            let mutation = match bold {
                true => Mutation::EditSection {
                    page: page.clone(),
                    block: view.block.clone(),
                    edits: vec![marked[at % 2].clone()],
                },
                false => Mutation::RenamePage {
                    page: page.clone(),
                    title: format!("Again {}", at % 2),
                },
            };
            let request = Request {
                actor: person(),
                origin: Origin::Ui,
                mutation,
            };
            done += usize::from(workspace.apply(request).is_ok());
            if dice.below(6) == 0 {
                let _ = workspace.undo(&person());
            }
        }
        done
    }
}

fn below(dice: &mut Dice, rows: &[RowId]) -> Place<RowId> {
    match dice.one_of(rows) {
        Some(row) if dice.below(5) > 0 => Place::After(row.clone()),
        _ => Place::Last,
    }
}

pub(super) fn stand_last<S: Store>(
    workspace: &mut Workspace<S>,
    table: &BlockId,
    rows: &[RowId],
) -> bool {
    let index = workspace.database_index(table).unwrap().1;
    let first = index.at(&rows[0]).unwrap().spot();
    let known = |id: &str| rows.iter().any(|row| row.as_str() == id);
    let mut gone = index.gone.iter().filter(|(_, id)| !known(id));
    index.row_ids().ends_with(rows)
        && gone.all(|(sort, id)| compare((Some(sort), id), first).is_lt())
}

fn stands_below(
    workspace: &mut Workspace<Flaky>,
    mutation: &Mutation,
    created: Option<&Created>,
) -> bool {
    if let (Mutation::MoveRows { to, .. }, Some(Created::Rows(made))) = (mutation, created) {
        return stand_last(workspace, to, made);
    }
    if let (
        Mutation::AddRow {
            block,
            place: Place::Last,
            ..
        },
        Some(Created::Row(row)),
    )
    | (
        Mutation::MoveRow {
            block,
            row,
            place: Place::Last,
            ..
        },
        None,
    ) = (mutation, created)
    {
        return stand_last(workspace, block, std::slice::from_ref(row));
    }
    let (order, above, new) = match (mutation, created) {
        (
            Mutation::AddRow {
                block,
                place: Place::After(above),
                ..
            },
            Some(Created::Row(row)),
        )
        | (
            Mutation::MoveRow {
                block,
                row,
                place: Place::After(above),
                ..
            },
            None,
        ) => {
            let index = workspace.database_index(block).unwrap().1;
            let order = index.row_ids().iter().map(RowId::to_string).collect();
            (order, above.to_string(), row.to_string())
        }
        (
            Mutation::AddSection {
                page,
                after: Some(above),
                ..
            },
            Some(Created::Block { view, .. }),
        )
        | (
            Mutation::MoveViews {
                page,
                first: view,
                after: Some(above),
                ..
            },
            None,
        ) => {
            let views = workspace.views(page, 0, usize::MAX).unwrap();
            let order = views.iter().map(|view| view.id.to_string()).collect();
            (order, above.to_string(), view.to_string())
        }
        _ => return true,
    };
    let order: Vec<String> = order;
    order.windows(2).any(|pair| pair == [&*above, &*new])
}

fn text_edit(dice: &mut Dice) -> SectionEdit {
    let at = 1 + dice.below(12);
    let start = 1 + dice.below(12);
    let end = start + 1 + dice.below(6);
    let mark = [crate::TextMark::Bold, crate::TextMark::Italic][dice.below(2)].clone();
    let style = [
        crate::TextStyle::Paragraph,
        crate::TextStyle::Heading(2),
        crate::TextStyle::Bullet,
    ][dice.below(3)];
    match dice.below(16) {
        0..=2 => SectionEdit::Split { at, style },
        3 => SectionEdit::Style { at, style },
        4 | 5 => SectionEdit::Mark { start, end, mark },
        6 => SectionEdit::Unmark { start, end, mark },
        7 => SectionEdit::Indent {
            at,
            level: u8::try_from(dice.below(3)).unwrap(),
        },
        8 => SectionEdit::Value {
            at,
            formula: "1+2".into(),
        },
        9 => SectionEdit::Append { style },
        10 | 11 => SectionEdit::Splice {
            at,
            delete: 1 + dice.below(6),
            insert: String::new(),
        },
        _ => SectionEdit::Splice {
            at,
            delete: dice.below(3),
            insert: ["x", "Pay", " new", "\u{1f642}"][dice.below(4)].into(),
        },
    }
}

fn change(workspace: &mut Workspace<Flaky>, dice: &mut Dice, known: &Known) -> Option<Mutation> {
    let page = dice.one_of(&known.pages)?.clone();
    let table = dice.one_of(&known.tables)?.clone();
    let views = workspace.views(&page, 0, 50).unwrap_or_default();
    let everything = crate::RowQuery {
        sorts: Vec::new(),
        filters: Vec::new(),
        unit: crate::GroupUnit::default(),
        within: Vec::new(),
        start: 0,
        limit: 50,
        search: None,
        totals: Vec::new(),
        empty_groups: None,
    };
    let rows: Vec<RowId> = workspace
        .rows(&table, &everything)
        .map(|rows| rows.rows.into_iter().map(|row| row.id).collect())
        .unwrap_or_default();
    let fields = workspace.database(&table).ok().flatten()?.fields;
    Some(match dice.below(14) {
        0 => Mutation::AddSection {
            id: None,
            page,
            after: dice.one_of(&views).map(|view| view.id.clone()),
            text: format!("Day {}", dice.below(9)),
        },
        1..=4 => Mutation::EditSection {
            page,
            block: dice.one_of(&views)?.block.clone(),
            edits: match known.writes {
                true => (0..=dice.below(3)).map(|_| text_edit(dice)).collect(),
                false => vec![SectionEdit::Splice {
                    at: 1,
                    delete: 0,
                    insert: "x".into(),
                }],
            },
        },
        5 => Mutation::RemoveView {
            page,
            view: dice.one_of(&views)?.id.clone(),
        },
        6 => Mutation::RenamePage {
            page,
            title: format!("Trip {}", dice.below(9)),
        },
        7 | 8 => Mutation::AddRow {
            block: table,
            place: below(dice, &rows),
            cells: vec![(fields[0].id.clone(), Cell::Text("Rent".into()))],
        },
        9 | 10 => {
            let row = dice.one_of(&rows)?.clone();
            let field = dice.one_of(&fields)?;
            let options = field.options.iter().map(|option| option.id.clone());
            let held: Vec<_> = options.filter(|_| dice.below(2) == 0).collect();
            Mutation::SetCell {
                block: table,
                row,
                field: field.id.clone(),
                value: match field.kind {
                    FieldKind::Select if held.is_empty() => Cell::Empty,
                    FieldKind::Select => Cell::Options(held),
                    _ => Cell::Text(format!("{}", dice.below(9))),
                },
            }
        }
        11 => Mutation::RemoveRow {
            block: table,
            row: dice.one_of(&rows)?.clone(),
        },
        12 if known.tables.len() < 4 => Mutation::AddDatabaseBlock {
            id: None,
            page,
            after: None,
            name: "More".into(),
            layout: Layout::Table,
        },
        13 if known.pages.len() < 5 => Mutation::CreatePage {
            table: None,
            id: None,
            area: known.area.clone(),
            parent: None,
            title: "Faro".into(),
        },
        _ => match dice.below(8) {
            0 => Mutation::DeletePage { page },
            1 => Mutation::DeleteTable { block: table },
            2 | 3 => Mutation::MoveRow {
                block: table,
                row: dice.one_of(&rows)?.clone(),
                place: below(dice, &rows),
                group: None,
                from: None,
                sub: None,
            },
            4 | 5 => Mutation::MoveRows {
                from: table,
                rows: vec![dice.one_of(&rows)?.clone()],
                to: dice.one_of(&known.tables)?.clone(),
                fields: Vec::new(),
                apart: false,
            },
            _ => {
                let view = dice.one_of(&views)?.id.clone();
                Mutation::MoveViews {
                    page,
                    first: view.clone(),
                    last: view,
                    after: dice.one_of(&views).map(|view| view.id.clone()),
                }
            }
        },
    })
}

#[test]
fn undo_takes_back_what_a_person_typed_on_two_devices_at_once() {
    let mut here = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut here);
    let (block, _) = add_text(&mut here, &page, None, "Beds");
    let base = here.store.inner.clone();
    let mut there = Workspace::open(Flaky {
        inner: base.clone(),
        ..Flaky::default()
    })
    .unwrap();
    let types = |workspace: &mut Workspace<Flaky>, insert: &str| {
        let splice = SectionEdit::Splice {
            at: 1,
            delete: 0,
            insert: insert.into(),
        };
        let edit = Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![splice],
        };
        apply(workspace, edit).unwrap();
    };
    types(&mut here, "two ");
    types(&mut there, "new ");
    joined_by(&mut here, &mut there, base);
    let typed = text_of(&mut here, &page, &block).unwrap();
    assert!(typed.contains("two ") && typed.contains("new "));
    here.undo(&Actor::Person(PersonId::new("benni"))).unwrap();
    assert_eq!(text_of(&mut here, &page, &block).unwrap(), "Beds");
}

#[test]
fn undo_takes_back_a_conflict_with_the_change_that_settled_it() {
    for first in [true, false] {
        let mut here = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut here);
        let table = commands::table_on(&mut here, &page, "Tasks");
        let name = here.database(&table).unwrap().unwrap().fields[0].id.clone();
        let add = Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: vec![(name.clone(), Cell::Text("Open".into()))],
        };
        let Created::Row(row) = created(&mut here, add) else {
            panic!("a row")
        };
        let base = here.store.inner.clone();
        let mut there = Workspace::open(Flaky {
            inner: base.clone(),
            ..Flaky::default()
        })
        .unwrap();
        let mut set = Vec::new();
        let mut write = |workspace: &mut Workspace<Flaky>, value: &str| {
            let change = Mutation::SetCell {
                block: table.clone(),
                row: row.clone(),
                field: name.clone(),
                value: Cell::Text(value.into()),
            };
            set.push(apply(workspace, change).unwrap().action);
        };
        write(&mut here, "Here");
        if first {
            write(&mut here, "Still here");
        }
        write(&mut there, "There");
        joined_by(&mut here, &mut there, base);
        write(&mut here, "Settled");
        here.revert(&Actor::Person(PersonId::new("benni")), &set)
            .unwrap();
        assert_eq!(here.row_title(&table, &row).unwrap(), "Open");
    }
}

#[test]
fn a_long_group_that_was_redone_is_reverted_in_steps_that_grow_with_it() {
    let steps = |count: usize| {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut w);
        let (block, _) = add_text(&mut w, &page, None, "Beds");
        let owner = Actor::Person(PersonId::new("benni"));
        let mut typed = Vec::new();
        for _ in 0..count {
            let splice = SectionEdit::Splice {
                at: 1,
                delete: 0,
                insert: "x".into(),
            };
            let edit = Mutation::EditSection {
                page: page.clone(),
                block: block.clone(),
                edits: vec![splice],
            };
            typed.push(apply(&mut w, edit).unwrap().action);
        }
        w.undo(&owner).unwrap().unwrap();
        assert_eq!(text_of(&mut w, &page, &block).unwrap(), "Beds");
        w.redo(&owner).unwrap().unwrap();
        let typed_again = format!("{}Beds", "x".repeat(count));
        assert_eq!(text_of(&mut w, &page, &block).unwrap(), typed_again);
        let (reverted, steps) = work_of(|| w.revert(&owner, &typed));
        reverted.unwrap();
        assert_eq!(text_of(&mut w, &page, &block).unwrap(), "Beds");
        steps
    };
    let (short, long) = (steps(8), steps(80));
    assert!(short > 8 && long < short * 11, "{short} {long}");
}
