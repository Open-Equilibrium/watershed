use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::wander::{Wander, person};
use super::*;
use crate::{Cell, Passage, RowId, RowQuery, SectionEdit, TextMark};

const SEEDS: u64 = 60;

fn everything() -> RowQuery {
    RowQuery {
        sorts: Vec::new(),
        filters: Vec::new(),
        unit: crate::GroupUnit::default(),
        within: Vec::new(),
        start: 0,
        limit: 500,
        search: None,
        totals: Vec::new(),
        empty_groups: None,
    }
}

fn page_shown(w: &mut Workspace<Flaky>, page: &PageId, shown: &mut String) {
    for view in w.views(page, 0, usize::MAX).unwrap() {
        writeln!(shown, "{view:?}").unwrap();
        if let Some(mut text) = w.section(page, &view.block).unwrap() {
            for paragraph in &mut text {
                let (words, id) = (paragraph.text(), paragraph.id.clone());
                writeln!(
                    shown,
                    "{id} {:?} {} {words}",
                    paragraph.style, paragraph.indent
                )
                .unwrap();
                for run in &mut paragraph.runs {
                    for mark in &mut run.marks {
                        if let TextMark::Value { id, .. } = mark {
                            *id = None;
                        }
                    }
                    for letter in run.text.chars().filter(|_| !run.marks.is_empty()) {
                        writeln!(shown, "{letter} {:?}", run.marks).unwrap();
                    }
                }
            }
        }
    }
    for comment in w.comments(page).unwrap() {
        writeln!(shown, "{comment:?}").unwrap();
    }
}

fn shown(w: &mut Workspace<Flaky>) -> String {
    let mut shown = String::new();
    for area in w.areas().unwrap() {
        writeln!(shown, "{area:?}").unwrap();
        for page in w.pages(&area.id).unwrap() {
            writeln!(shown, "{} {} {:?}", page.id, page.title, page.parent).unwrap();
            page_shown(w, &page.id, &mut shown);
        }
    }
    for table in w.tables().unwrap() {
        writeln!(shown, "{table:?}").unwrap();
        writeln!(shown, "{:?}", w.database(&table.id).unwrap()).unwrap();
        for row in w.rows(&table.id, &everything()).unwrap().rows {
            let cells: BTreeMap<_, _> = row.cells.into_iter().collect();
            writeln!(shown, "{} {cells:?}", row.id).unwrap();
            let page = w.row_page(&table.id, &row.id).unwrap();
            page_shown(w, &page, &mut shown);
        }
    }
    shown
}

fn assert_same(now: &str, before: &str, at: &str) {
    let only = |one: &str, other: &str| {
        let lines = one.lines().filter(|line| !other.contains(line));
        lines.collect::<Vec<_>>().join("\n")
    };
    let (new, lost) = (only(now, before), only(before, now));
    assert!(
        now == before,
        "{at}\nonly now:\n{new}\nonly before:\n{lost}"
    );
}

fn words(shown: &str) -> BTreeSet<&str> {
    let found = shown.match_indices("zq");
    found.filter_map(|(at, _)| shown.get(at..at + 6)).collect()
}

struct Mixed {
    on: Wander,
    link: FieldId,
    by_word: BTreeMap<String, ActionId>,
    unsure: usize,
}

impl Mixed {
    fn new(seed: u64) -> Self {
        let mut on = Wander::writing(seed);
        let page = on.known.pages[0].clone();
        let to = on.known.tables[0].clone();
        let from = commands::table_on(&mut on.here, &page, "Clients");
        let add = Mutation::AddField {
            block: from.clone(),
            place: Place::Last,
            name: "Of".into(),
            kind: FieldKind::Link,
        };
        let Created::Field(link) = created(&mut on.here, add) else {
            panic!("a field")
        };
        let set = Mutation::SetFieldLink {
            block: from.clone(),
            field: link.clone(),
            table: Some(to),
        };
        apply(&mut on.here, set).unwrap();
        on.known.tables.push(from);
        Self {
            on,
            link,
            by_word: BTreeMap::new(),
            unsure: 0,
        }
    }

    fn some_text(&mut self) -> Option<(PageId, ViewId, BlockId, String)> {
        let Wander {
            here, dice, known, ..
        } = &mut self.on;
        let page = dice.one_of(&known.pages)?.clone();
        let views = here.views(&page, 0, 50).ok()?;
        let view = dice.one_of(&views)?.clone();
        let text = text_of(here, &page, &view.block)?;
        Some((page, view.id, view.block, text))
    }

    fn mutation(&mut self, word: &str) -> Option<Mutation> {
        let kind = self.on.dice.below(18);
        let word = word.to_owned();
        if (1..7).contains(&kind) {
            let (page, view, block, text) = self.some_text()?;
            let at = 1 + self.on.dice.below(text.chars().count() + 1);
            let edit = |edits| Mutation::EditSection {
                page: page.clone(),
                block: block.clone(),
                edits,
            };
            return Some(match kind {
                1 | 2 => edit(vec![SectionEdit::Splice {
                    at,
                    delete: 0,
                    insert: format!(" {word} "),
                }]),
                3 => Mutation::BreakSection {
                    page,
                    view,
                    at,
                    id: None,
                },
                4 => Mutation::JoinSection { page, view },
                5 => {
                    let to = self.on.dice.one_of(&self.on.known.pages)?.clone();
                    edit(vec![SectionEdit::Mark {
                        start: 1,
                        end: at.max(2),
                        mark: TextMark::Link(format!("{}{to}", crate::PAGE_LINK)),
                    }])
                }
                _ => {
                    let line = text.lines().find(|line| line.len() > 3)?.to_owned();
                    let passage = |old: &str, new: &str| Passage {
                        old: old.to_owned(),
                        new: new.to_owned(),
                    };
                    Mutation::EditPage {
                        read: self.on.here.history(None, 1).unwrap().remove(0).id,
                        passages: vec![
                            passage(&line, ""),
                            passage("", &format!("{line}\n\n{word}")),
                        ],
                        page,
                        hidden: Vec::new(),
                    }
                }
            });
        }
        let Wander {
            here, dice, known, ..
        } = &mut self.on;
        let page = dice.one_of(&known.pages)?.clone();
        let table = dice.one_of(&known.tables)?.clone();
        let rows = here.rows(&table, &everything()).ok()?.rows.into_iter();
        let rows: Vec<RowId> = rows.map(|row| row.id).collect();
        let fields = here.database(&table).ok()??.fields;
        Some(match kind {
            0 => Mutation::AddSection {
                page,
                after: None,
                text: format!("Say {word}"),
                id: None,
            },
            7 => Mutation::AddRow {
                block: table,
                place: Place::First,
                cells: vec![(fields[0].id.clone(), Cell::Text(word))],
            },
            8..=10 => {
                let texts = fields
                    .into_iter()
                    .filter(|field| field.kind == FieldKind::Text);
                let texts: Vec<_> = texts.collect();
                Mutation::SetCell {
                    row: dice.one_of(&rows)?.clone(),
                    field: dice.one_of(&texts)?.id.clone(),
                    block: table,
                    value: Cell::Text(word),
                }
            }
            11 => Mutation::AddField {
                block: table,
                place: Place::Last,
                name: word,
                kind: FieldKind::Text,
            },
            12 => Mutation::AddComment {
                page: match dice.one_of(&rows) {
                    Some(row) if dice.below(2) == 0 => here.row_page(&table, row).ok()?,
                    _ => page,
                },
                text: word,
                answers: None,
                id: None,
            },
            13 => Mutation::CreatePage {
                area: known.area.clone(),
                parent: Some(page),
                title: word,
                id: None,
                table: None,
            },
            14 => Mutation::RenamePage { page, title: word },
            15 => Mutation::AddSection {
                page: here.row_page(&table, dice.one_of(&rows)?).ok()?,
                after: None,
                text: format!("Note {word}"),
                id: None,
            },
            16 => {
                let to = here.rows(&known.tables[0], &everything()).ok()?.rows;
                Mutation::SetCell {
                    block: known.tables[1].clone(),
                    row: here
                        .rows(&known.tables[1], &everything())
                        .ok()?
                        .rows
                        .first()?
                        .id
                        .clone(),
                    field: self.link.clone(),
                    value: Cell::Links(vec![dice.one_of(&to)?.id.clone()]),
                }
            }
            _ => Mutation::AddDatabaseBlock {
                id: None,
                page,
                after: None,
                name: word,
                layout: Layout::Table,
            },
        })
    }

    fn change(&mut self) {
        if self.on.dice.below(3) == 0 {
            let Wander {
                here, dice, known, ..
            } = &mut self.on;
            return known.change(here, dice);
        }
        let word = format!("zq{:04}", self.by_word.len());
        let Some(mutation) = self.mutation(&word) else {
            return;
        };
        let by = [person(), self.on.known.scribe.clone()][self.on.dice.below(2)].clone();
        let request = Request {
            actor: by,
            origin: Origin::Ui,
            mutation,
        };
        let Ok(applied) = self.on.here.apply(request) else {
            return;
        };
        self.by_word.insert(word, applied.action);
        if let Some(Created::Page(page)) = applied.created {
            self.on.known.pages.push(page);
        }
    }

    fn chosen(&mut self) -> Vec<ActionId> {
        let recent = self.on.here.store.inner.history(None, 25).unwrap();
        let standing = crate::revision_undo::left_standing(&recent);
        let agents = recent.iter().filter(|action| {
            standing.contains(&action.id) && matches!(action.actor, Actor::Agent { .. })
        });
        let agents: Vec<ActionId> = agents.map(|action| action.id.clone()).collect();
        let first = self.on.dice.below(agents.len().max(1));
        let count = [1, 1, 2, 4][self.on.dice.below(4)];
        agents.into_iter().skip(first).take(count).collect()
    }

    fn reopened(&mut self) {
        let store = Flaky {
            inner: self.on.here.store.inner.clone(),
            ..Flaky::default()
        };
        self.on.here = Workspace::open(store).unwrap();
    }

    fn revert(&mut self) -> Option<(String, usize)> {
        let ids = self.chosen();
        let before = shown(&mut self.on.here);
        let last = self.on.here.history(None, 1).unwrap().remove(0).id;
        let done = match self.on.here.revert(&person(), &ids) {
            Ok(done) => done,
            Err(error) => {
                assert_same(&shown(&mut self.on.here), &before, &format!("{error:?}"));
                assert_eq!(self.on.here.history(None, 1).unwrap()[0].id, last);
                return None;
            }
        };
        let after = shown(&mut self.on.here);
        self.unsure += usize::from(done.left.unnamed);
        let known: BTreeSet<&ActionId> = done.went.iter().flat_map(|went| &went.actions).collect();
        for word in words(&before).difference(&words(&after)) {
            let Some(by) = self.by_word.get(*word) else {
                continue;
            };
            let told = |went: &crate::Went| {
                let words = went.words.as_deref().unwrap_or_default();
                went.title.contains(word) || words.contains(word) || words.ends_with("…”")
            };
            assert!(
                ids.contains(by) || known.contains(by) || done.went.iter().any(told),
                "{word} by {by} went untold with {ids:?}: {:?}",
                done.went
            );
        }
        for went in done
            .went
            .iter()
            .filter(|went| went.title.starts_with("Set “"))
        {
            let words = self.by_word.iter();
            let mut set =
                words.filter(|(word, by)| went.actions.contains(by) && before.contains(&word[..]));
            let stays = |word: &String| {
                after.matches(&word[..]).count() == before.matches(&word[..]).count()
            };
            let all_stay = went.actions.len() == 1 && set.any(|(word, _)| stays(word));
            assert!(!all_stay, "{went:?} still stands after {ids:?}");
        }
        Some((before, done.went.len()))
    }
}

#[test]
fn undo_brings_back_all_that_went_with_reverts_and_each_loss_is_named() {
    let (mut reverted, mut named, mut several, mut unsure) = (0, 0, 0, 0);
    for seed in 0..SEEDS {
        let mut mixed = Mixed::new(seed);
        for _ in 0..3 {
            for _ in 0..14 {
                mixed.change();
            }
            let mut befores = Vec::new();
            for _ in 0..=mixed.on.dice.below(3) {
                let Some((before, went)) = mixed.revert() else {
                    continue;
                };
                befores.push(before);
                reverted += 1;
                named += usize::from(went > 0);
            }
            several += usize::from(befores.len() > 1);
            if mixed.on.dice.below(2) == 0 {
                mixed.reopened();
            }
            while let Some(before) = befores.pop() {
                mixed.on.here.undo(&person()).unwrap().unwrap();
                let now = shown(&mut mixed.on.here);
                assert_same(&now, &before, &format!("seed {seed}"));
                if mixed.on.dice.below(4) == 0 {
                    mixed.reopened();
                    let now = shown(&mut mixed.on.here);
                    assert_same(&now, &before, &format!("seed {seed} reopened"));
                }
            }
        }
        unsure += mixed.unsure;
    }
    assert!(
        reverted > 60 && named > 20 && several > 10 && unsure * 20 < reverted,
        "{reverted} {named} {several} {unsure}"
    );
}

#[test]
fn a_revert_says_that_more_may_be_gone_when_naming_it_fails() {
    let mut there = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let agent = commands::agent(&mut there, Template::CanManage.id());
    let (area, page) = new_page(&mut there);
    let table = commands::table_on(&mut there, &page, "Tickets");
    let add = Mutation::AddField {
        block: table.clone(),
        place: Place::Last,
        name: "Effort".into(),
        kind: FieldKind::Text,
    };
    let request = Request {
        actor: agent,
        origin: Origin::Ui,
        mutation: add,
    };
    let added = there.apply(request).unwrap();
    let Some(Created::Field(field)) = added.created else {
        panic!("a field")
    };
    let add = Mutation::AddRow {
        block: table,
        place: Place::Last,
        cells: vec![(field, Cell::Text("Mine".into()))],
    };
    apply(&mut there, add).unwrap();
    let mut unnamed = 0;
    for reads in 0.. {
        let store = Flaky {
            inner: there.store.inner.clone(),
            ..Flaky::default()
        };
        let mut here = Workspace::open(store).unwrap();
        here.store.read_fails_in = Some(reads);
        let done = here.revert(&person(), std::slice::from_ref(&added.action));
        if let Ok(done) = done {
            assert!(
                done.left.unnamed || !done.went.is_empty(),
                "{reads}: {done:?}"
            );
            unnamed += usize::from(done.left.unnamed);
        }
        if here.store.read_fails_in.is_some() {
            break;
        }
    }
    assert!(unnamed > 0);

    let rename = Mutation::RenamePage {
        page,
        title: "Trips".into(),
    };
    apply(&mut there, rename).unwrap();
    let store = Flaky {
        inner: there.store.inner.clone(),
        unreadable: Some(Document::Area(area)),
        ..Flaky::default()
    };
    let mut here = Workspace::open(store).unwrap();
    let done = here.revert(&person(), &[added.action]).unwrap();
    assert!(done.left.unnamed && !done.went.is_empty(), "{done:?}");
}
