use std::time::{Duration, Instant};

use super::typing_rows::Mover;
use super::*;
use crate::SectionEdit::{Insert, Splice};
use crate::{Changed, KeptKind, Operation, SectionEdit, TextMark};

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

pub(super) fn letters(at: usize, delete: usize, insert: &str) -> SectionEdit {
    Splice {
        at,
        delete,
        insert: insert.into(),
    }
}

struct Desk {
    w: Workspace<Flaky>,
    page: PageId,
    block: BlockId,
    now: i64,
}

impl Desk {
    fn with(text: &str) -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut w);
        let (block, _) = add_text(&mut w, &page, None, text);
        Self {
            w,
            page,
            block,
            now: 1_000_000,
        }
    }

    fn key(&mut self, edit: SectionEdit) -> Result<Applied, Error> {
        self.edits(vec![edit])
    }

    fn edits(&mut self, edits: Vec<SectionEdit>) -> Result<Applied, Error> {
        self.now += 100;
        let mutation = Mutation::EditSection {
            page: self.page.clone(),
            block: self.block.clone(),
            edits,
        };
        let request = Request {
            actor: owner(),
            origin: Origin::Ui,
            mutation,
        };
        self.w.type_at(request, self.now)
    }

    fn keys(&mut self, at: usize, text: &str) {
        for (n, key) in text.chars().enumerate() {
            self.key(letters(at + n, 0, &key.to_string())).unwrap();
        }
    }

    fn text(&mut self) -> String {
        text_of(&mut self.w, &self.page, &self.block).unwrap()
    }

    fn typed(&mut self) -> Vec<Action> {
        let all = self.w.store.history(None, usize::MAX).unwrap();
        let typed = |action: &Action| {
            matches!(
                &action.operation,
                Operation::Mutation(Mutation::EditSection { .. })
            )
        };
        all.into_iter().rev().filter(typed).collect()
    }

    fn draft(&mut self) -> Option<String> {
        self.w.store.kept(KeptKind::Typing, "section").unwrap()
    }

    fn reopened(self) -> Self {
        let mut store = self.w.into_store();
        store.writes_left = None;
        let w = Workspace::open(store).unwrap();
        assert!(!w.ended.contains(&Changed::Workspace), "nothing failed");
        Self { w, ..self }
    }
}

#[test]
fn forty_keys_are_one_action_and_forty_drafts() {
    let mut desk = Desk::with("");
    let text = "forty keys in one stretch are one Action";
    let before = desk.w.store.migrated;
    desk.keys(1, text);
    assert_eq!(desk.w.store.migrated - before, 40);
    assert_eq!(desk.text(), text);
    assert_eq!(desk.typed(), []);
    let id = desk.key(letters(41, 0, "!")).unwrap().action;
    desk.w.finish_typing().unwrap();
    assert_eq!(desk.w.take_ended(), []);
    let typed = desk.typed();
    assert_eq!(typed.len(), 1);
    assert_eq!((&typed[0].id, typed[0].at), (&id, desk.now));
    assert_eq!(typed[0].began, Some(1_000_100));
    let whole = Mutation::EditSection {
        page: desk.page.clone(),
        block: desk.block.clone(),
        edits: vec![letters(1, 0, &format!("{text}!"))],
    };
    assert_eq!(typed[0].operation, Operation::Mutation(whole));
    assert_eq!(desk.draft(), None);
    let mut desk = desk.reopened();
    assert_eq!(desk.text(), format!("{text}!"));
    assert_eq!(desk.typed().len(), 1);
    let hits = desk.w.search("stretch", crate::Found::Text, 10).unwrap();
    assert_eq!(hits.len(), 1);
}

#[test]
fn a_stop_at_any_write_loses_and_doubles_no_key() {
    let edits = [
        letters(1, 0, "a"),
        letters(2, 0, "b"),
        letters(2, 1, ""),
        letters(2, 0, "🙂"),
        letters(1, 0, "c"),
        letters(2, 0, "d"),
    ];
    let texts = ["|", "a|", "ab|", "a|", "a🙂|", "ca🙂|", "cda🙂|"];
    let mut stops = 0;
    for crash in [true, false] {
        for left in 0..20 {
            assert!(left < 19, "all six keys fit in so many writes");
            let mut desk = Desk::with("|");
            desk.w.store.writes_left = Some(left);
            let mut kept = 0;
            for edit in &edits {
                match desk.key(edit.clone()) {
                    Ok(_) => kept += 1,
                    Err(Error::Storage(_)) => break,
                    Err(error) => panic!("{edit:?}: {error:?}"),
                }
            }
            let done = desk.w.finish_typing().is_ok() && kept == edits.len();
            stops += usize::from(!done);
            if crash {
                desk = desk.reopened();
            } else {
                desk.w.store.writes_left = None;
                desk.w.finish_typing().unwrap();
            }
            assert_eq!(desk.text(), texts[kept], "{left} writes, crash {crash}");
            assert_eq!(desk.draft(), None);
            let groups = [0, 1, 1, 1, 1, 2, 2][kept];
            assert_eq!(desk.typed().len(), groups, "{left} writes, crash {crash}");
            let mut again = desk.reopened();
            assert_eq!(again.text(), texts[kept]);
            assert_eq!(again.typed().len(), groups);
            if done {
                break;
            }
        }
    }
    assert_eq!(stops, 14);
}

#[test]
fn an_end_that_failed_is_made_up_for_by_the_next_key() {
    let mut desk = Desk::with("");
    desk.keys(1, "ab");
    desk.w.store.failing_once = true;
    desk.w.finish_typing().unwrap_err();
    assert!(desk.w.typing.is_some(), "it waits for its own Page");
    desk.w.store.writes_left = Some(0);
    for _ in 0..3 {
        let tried = Instant::now();
        let full = desk.w.finish_typing();
        assert!(matches!(full, Err(Error::Storage(_))), "{full:?}");
        let waits = !desk.w.typing_may_end();
        assert!(waits || tried.elapsed() >= Duration::from_secs(1));
    }
    desk.w.store.writes_left = None;
    desk.keys(3, "c");
    assert!(desk.w.typing_may_end(), "the wait ends with the failure");
    assert_eq!(desk.typed().len(), 1);
    assert_eq!(desk.text(), "abc");
    desk.w.finish_typing().unwrap();
    assert_eq!((desk.text().as_str(), desk.typed().len()), ("abc", 2));
}

#[test]
fn undo_and_redo_wait_for_a_text_that_is_not_stored_yet() {
    let mut desk = Desk::with("");
    for name in ["Home", "Work"] {
        let name = name.into();
        apply(&mut desk.w, Mutation::RenameWorkspace { name }).unwrap();
    }
    desk.w.undo(&owner()).unwrap().unwrap();
    desk.keys(1, "c");
    desk.w.store.failing_once = true;
    desk.w.finish_typing().unwrap_err();
    for refused in [desk.w.redo(&owner()), desk.w.undo(&owner())] {
        assert!(matches!(refused, Err(Error::Storage(_))), "{refused:?}");
        assert_eq!(desk.w.name_and_icon().unwrap().0, "Home");
    }
    desk.w.finish_typing().unwrap();
    assert!(desk.w.redo(&owner()).unwrap().is_none());
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!((desk.text().as_str(), desk.typed().len()), ("", 1));
    assert_eq!(desk.w.name_and_icon().unwrap().0, "Home");
}

const LOST: &str = "# kept *as is*";
const RECOVERED: &str = "Recovered text";

fn pages(w: &mut Workspace<Flaky>) -> Vec<(AreaId, PageId, String)> {
    let mut found = Vec::new();
    for area in w.areas().unwrap() {
        for page in w.pages(&area.id).unwrap_or_default() {
            found.push((area.id.clone(), page.id, page.title));
        }
    }
    found
}

pub(super) fn recovered(w: &mut Workspace<Flaky>) -> Vec<(AreaId, PageId, String)> {
    let mut found = pages(w);
    found.retain(|(_, _, title)| title == RECOVERED);
    for (_, page, text) in &mut found {
        let shown = w.views(page, 0, 10).unwrap();
        let [view] = &shown[..] else {
            panic!("{shown:?}")
        };
        *text = text_of(w, page, &view.block).unwrap();
    }
    found
}

fn keep_raw(store: &mut Flaky, value: &str) {
    let raw = crate::Write::Keep {
        kind: KeptKind::Typing,
        id: "section".into(),
        value: Some(value.into()),
    };
    store.inner.migrate(&[raw]).unwrap();
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Damage {
    Page,
    Area,
    Draft,
}

fn readers(w: &mut Workspace<Flaky>, page: &PageId, agents: &[Actor]) -> Vec<bool> {
    let may = |agent: &Actor| {
        let permission = w.authority(agent).unwrap();
        let scope = crate::role::Scope::Page(page.clone());
        w.permission_allows(&permission, &scope).unwrap().read
    };
    agents.iter().map(may).collect()
}

#[test]
fn a_draft_that_fits_nowhere_comes_back_where_only_readers_of_its_page_can_read() {
    for damage in [Damage::Page, Damage::Area, Damage::Draft] {
        for protected in [true, false] {
            let mut desk = Desk::with("");
            let shared = desk.w.areas().unwrap().remove(0).id;
            let (private, page) = new_page(&mut desk.w);
            (desk.block, _) = add_text(&mut desk.w, &page, None, "");
            desk.page = page.clone();
            let targets = [
                crate::Target::Area(shared),
                crate::Target::Area(private.clone()),
                crate::Target::Page(page.clone()),
                crate::Target::Workspace,
            ];
            let roles = targets.map(|target| commands::role(&mut desk.w, vec![target]));
            if protected {
                let guard = Mutation::ProtectPage {
                    page: page.clone(),
                    roles: vec![roles[2].clone()],
                };
                apply(&mut desk.w, guard).unwrap();
            }
            let agents =
                roles.map(|role| commands::agent_in(&mut desk.w, role.as_str(), role.clone()));
            let before = readers(&mut desk.w, &page, &agents);
            assert_eq!(before, [false, true, true, true]);
            desk.keys(1, LOST);
            let mut store = desk.w.into_store();
            match damage {
                Damage::Page => store.inner.spoil(&Document::Page(page.clone())),
                Damage::Area => store.inner.spoil(&Document::Area(private.clone())),
                Damage::Draft => keep_raw(&mut store, LOST),
            }
            let mut w = Workspace::open(store).unwrap();
            let [(area, copy, text)] = &recovered(&mut w)[..] else {
                panic!("one Page after {damage:?}")
            };
            assert_eq!(text, LOST);
            let known = damage == Damage::Page;
            assert_eq!(*area == private, known, "{damage:?}");
            let now = readers(&mut w, copy, &agents);
            assert_eq!(now, [false, known, known, true], "{damage:?} {protected}");
            let entries = w.pages(area).unwrap();
            let entry = entries.iter().find(|entry| entry.id == *copy).unwrap();
            assert_eq!(entry.protected, protected || !known, "{damage:?}");
            assert_eq!(w.search("kept", crate::Found::Text, 9).unwrap().len(), 1);
            assert_eq!(w.store.kept(KeptKind::Typing, "section").unwrap(), None);
            if damage != Damage::Area {
                w.undo(&owner()).unwrap().unwrap();
                assert_eq!(recovered(&mut w), []);
            }
        }
    }
}

#[test]
fn an_erased_text_does_not_come_back_and_a_lost_page_keeps_no_deletion() {
    let whole = "one two";
    let cases: [(&[SectionEdit], &str); 5] = [
        (&[letters(1, 0, "ab"), letters(1, 2, "")], ""),
        (&[letters(4, 3, "")], ""),
        (&[letters(4, 0, "a🙂b"), letters(5, 3, "")], "a"),
        (&[letters(4, 0, "abc"), letters(5, 2, "x")], "ax"),
        (&[letters(4, 2, "ab"), letters(4, 2, "cd")], "cd"),
    ];
    for (edits, left) in cases {
        let mut desk = Desk::with(whole);
        for edit in edits {
            desk.key(edit.clone()).unwrap();
        }
        assert_eq!(desk.typed(), [], "{edits:?}");
        let mut store = desk.w.into_store();
        store.inner.spoil(&Document::Page(desk.page));
        let mut w = Workspace::open(store).unwrap();
        let texts: Vec<String> = recovered(&mut w).into_iter().map(|one| one.2).collect();
        let wanted: &[&str] = if left.is_empty() { &[] } else { &[left] };
        assert_eq!(texts, wanted, "{edits:?}");
        assert!(w.typing_held().is_none());
    }
}

#[test]
fn a_draft_that_cannot_be_read_or_committed_stays_and_every_read_works() {
    for deletes in [true, false] {
        for unread in [true, false] {
            let mut desk = Desk::with("one");
            let edit = letters(1, usize::from(deletes), if deletes { "" } else { "x" });
            desk.key(edit).unwrap();
            let text = desk.text();
            let mut store = desk.w.into_store();
            if unread {
                store.device_failing = true;
            } else {
                store.writes_left = Some(0);
            }
            let mut desk = Desk {
                w: Workspace::open(store).unwrap(),
                ..desk
            };
            desk.now += 60_000;
            assert!(desk.w.ended.contains(&Changed::Workspace), "it is told");
            assert_eq!(desk.text(), if unread { "one" } else { &text });
            assert!(desk.w.typing_rests_in().is_none());
            if !unread {
                let full = desk.key(letters(1, 0, "y"));
                assert!(matches!(full, Err(Error::Storage(_))), "{full:?}");
            }
            let rename = Mutation::RenameWorkspace {
                name: "Home".into(),
            };
            let full = apply(&mut desk.w, rename.clone());
            assert_eq!(full.is_ok(), unread, "{full:?}");
            assert_eq!(desk.w.name_and_icon().unwrap().0 == "Home", unread);
            let add = Mutation::AddSection {
                id: None,
                page: desk.page.clone(),
                after: None,
                text: "more".into(),
            };
            let refused = apply(&mut desk.w, add);
            assert!(matches!(refused, Err(Error::Storage(_))), "{refused:?}");
            desk.w.store.device_failing = false;
            desk.w.store.writes_left = None;
            assert!(desk.draft().is_some());
            desk.key(letters(1, 0, "y")).unwrap();
            assert_eq!(desk.text(), format!("y{text}"));
            desk.w.finish_typing().unwrap();
            if !unread {
                apply(&mut desk.w, rename).unwrap();
            }
            assert_eq!(recovered(&mut desk.w), []);
        }
    }
}

fn typed_on_a_page_the_disk_cannot_read() -> (Desk, AreaId, PageId, BlockId) {
    let mut desk = Desk::with("one");
    let area = desk.w.areas().unwrap()[0].id.clone();
    let other = commands::page_in(&mut desk.w, &area, "Other");
    let (there, _) = add_text(&mut desk.w, &other, None, "");
    desk.keys(4, " two");
    let mut store = desk.w.into_store();
    store.unreadable = Some(Document::Page(desk.page.clone()));
    let desk = Desk {
        w: Workspace::open(store).unwrap(),
        ..desk
    };
    (desk, area, other, there)
}

#[test]
fn a_held_draft_refuses_only_what_touches_its_page() {
    let (mut desk, area, other, there) = typed_on_a_page_the_disk_cannot_read();
    let draft = desk.draft();
    let page = desk.page.clone();
    let table = commands::table_on(&mut desk.w, &other, "Costs");
    let rename = Mutation::RenameDatabase {
        block: table,
        name: "Bills".into(),
    };
    apply(&mut desk.w, rename).unwrap();
    let refused = [
        Mutation::DeletePage { page: page.clone() },
        Mutation::MovePage {
            page: page.clone(),
            parent: None,
            place: crate::Place::Last,
        },
        Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: String::new(),
        },
    ];
    for mutation in refused {
        let named = format!("{mutation:?}");
        let refused = apply(&mut desk.w, mutation);
        assert!(matches!(refused, Err(Error::Storage(_))), "{named}");
        assert_eq!(desk.w.pages(&area).unwrap().len(), 2, "{named}");
    }
    let all = desk.w.store.history(None, usize::MAX).unwrap();
    let made = all.iter().rev().filter(|action| {
        matches!(
            &action.operation,
            Operation::Mutation(Mutation::CreateArea { .. } | Mutation::CreatePage { .. })
        )
    });
    let made: Vec<ActionId> = made.take(2).map(|action| action.id.clone()).collect();
    for made in made {
        let refused = desk.w.revert(&owner(), &[made]);
        refused.expect_err("its Page and Area are not taken away");
        assert_eq!(desk.w.pages(&area).unwrap().len(), 2);
    }
    let (block, at) = (desk.block.clone(), desk.typed().len());
    (desk.page, desk.block) = (other, there);
    desk.keys(1, "abc");
    assert_eq!((desk.text().as_str(), desk.typed().len()), ("abc", at + 3));
    assert_eq!(desk.draft(), draft, "the one draft is not written over");
    desk.w.store.unreadable = None;
    desk.w.finish_typing().unwrap();
    assert_eq!(text_of(&mut desk.w, &page, &block).unwrap(), "one two");
    let last = desk.typed().pop().unwrap();
    assert_eq!(last.began, Some(1_000_100));
}

#[test]
fn a_draft_committed_after_other_actions_keeps_history_versions_and_undo_in_order() {
    let mut desk = Desk::with("one");
    let page = desk.page.clone();
    let table = commands::table_on(&mut desk.w, &page, "Costs");
    let row = || Mutation::AddRow {
        block: table.clone(),
        place: crate::Place::Last,
        cells: Vec::new(),
    };
    let an_hour_ago = crate::clock::now_ms() - 3_600_000;
    desk.now = an_hour_ago;
    desk.keys(4, " two");
    let mut store = desk.w.into_store();
    store.unreadable = Some(Document::Page(page.clone()));
    let mut w = Workspace::open(store).unwrap();
    let between = apply(&mut w, row()).unwrap().action;
    w.store.unreadable = None;
    w.finish_typing().unwrap();
    let state = |w: &mut Workspace<Flaky>| {
        let text = text_of(w, &page, &desk.block).unwrap();
        (text, w.rows(&table, &row_query()).unwrap().rows.len())
    };
    assert_eq!(state(&mut w), ("one two".into(), 1));
    let all = w.store.history(None, 2).unwrap();
    assert_eq!(
        (all[0].began, &all[1].id),
        (Some(an_hour_ago + 100), &between)
    );
    assert!(
        all[0].at >= all[1].at,
        "the newest Action is not the older one"
    );
    let versions = w.versions(&page).unwrap();
    assert!(versions.is_sorted_by(|newer, older| newer.at >= older.at));
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(state(&mut w), ("one".into(), 1));
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(state(&mut w), ("one".into(), 0));
    w.redo(&owner()).unwrap().unwrap();
    w.redo(&owner()).unwrap().unwrap();
    assert_eq!(state(&mut w), ("one two".into(), 1));
}

#[test]
fn a_page_that_cannot_be_read_for_a_moment_keeps_its_draft() {
    let mut desk = Desk::with("one");
    desk.key(letters(1, 1, "")).unwrap();
    let mut store = desk.w.into_store();
    store.unreadable = Some(Document::Page(desk.page.clone()));
    let mut w = Workspace::open(store).unwrap();
    assert!(matches!(w.typing_held(), Some(Error::Storage(_))));
    w.store.unreadable = None;
    w.finish_typing().unwrap();
    assert_eq!(text_of(&mut w, &desk.page, &desk.block).unwrap(), "ne");
}

#[test]
fn a_clock_set_back_ends_the_rest_at_once() {
    let mut desk = Desk::with("");
    desk.now = crate::clock::now_ms() + 3_600_000;
    desk.keys(1, "a");
    assert_eq!(desk.w.typing_rests_in(), Some(Duration::ZERO));
}

#[test]
fn what_an_ended_stretch_changed_is_told_even_if_the_next_write_fails() {
    let mut desk = Desk::with("");
    desk.keys(1, "ab");
    let mut store = desk.w.into_store();
    store.inner.spoil(&Document::Page(desk.page));
    store.writes_left = Some(0);
    let mut w = Workspace::open(store).unwrap();
    w.store.writes_left = None;
    let refused = w.type_into(Request {
        actor: owner(),
        origin: Origin::Ui,
        mutation: Mutation::DeletePage {
            page: PageId::stored("nowhere"),
        },
    });
    assert_eq!(refused.unwrap_err(), Error::NotFound);
    let area = pages(&mut w)[0].0.clone();
    assert!(w.take_ended().contains(&Changed::Pages(area)));
    assert_eq!(w.take_ended(), []);
}

struct Told {
    page: PageId,
    block: BlockId,
    text: Vec<char>,
}

struct Model {
    w: Option<Workspace<Flaky>>,
    now: i64,
    pages: Vec<Told>,
    mover: Mover,
    lost: Vec<PageId>,
    unreadable: bool,
    recovered: Vec<String>,
    name: String,
    letters: u32,
    full: bool,
    refused: usize,
    shown_held: usize,
    moved: [usize; 3],
}

impl Model {
    fn new() -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        apply(&mut w, name("0")).unwrap();
        let mover = Mover::new(&mut w);
        let mut model = Self {
            w: Some(w),
            now: 1_000_000,
            pages: Vec::new(),
            mover,
            lost: Vec::new(),
            unreadable: false,
            recovered: Vec::new(),
            name: "0".into(),
            letters: 0x4E00,
            full: false,
            refused: 0,
            shown_held: 0,
            moved: [0; 3],
        };
        model.add_page();
        model.add_page();
        model
    }

    fn w(&mut self) -> &mut Workspace<Flaky> {
        self.w.as_mut().unwrap()
    }

    fn add_page(&mut self) {
        let (_, page) = new_page(self.w());
        let (block, _) = add_text(self.w(), &page, None, "");
        self.pages.push(Told {
            page,
            block,
            text: Vec::new(),
        });
    }

    fn on(&mut self, on: usize) -> (&PageId, &BlockId, &mut Vec<char>) {
        match self.pages.get_mut(on) {
            Some(told) => (&told.page, &told.block, &mut told.text),
            None => (&self.mover.page, &self.mover.block, &mut self.mover.text),
        }
    }

    fn key(&mut self, on: usize, dice: &mut wander::Dice) {
        let letter = char::from_u32(self.letters).unwrap();
        let (page, block, text) = self.on(on);
        let end = text.len();
        let at = if dice.below(6) == 0 {
            dice.below(end + 1)
        } else {
            end
        };
        let delete = if dice.below(3) == 0 { at.min(1) } else { 0 };
        let from = at - delete;
        let insert = (delete == 0).then_some(letter);
        let text = insert.map(String::from).unwrap_or_default();
        let request = typed_on(
            (page.clone(), block.clone()),
            letters(1 + from, delete, &text),
        );
        self.letters += 1;
        let now = self.now;
        match self.w().type_at(request, now) {
            Ok(_) => drop(self.on(on).2.splice(from..from + delete, insert)),
            Err(Error::NoChange) if delete == 0 && insert.is_none() => {}
            Err(error) => self.refuse(&error),
        }
    }

    fn key_on_a_closed_page(&mut self, at: usize) {
        let Some(place) = self.mover.closed(at) else {
            return;
        };
        let now = self.now;
        match self.w().type_at(typed_on(place, letters(1, 0, "x")), now) {
            Err(Error::Refused(_)) => {}
            Err(error) => self.refuse(&error),
            Ok(_) => panic!("a closed Page takes a key"),
        }
    }

    fn move_row(&mut self, dice: &mut wander::Dice) {
        if dice.below(3) == 0 {
            self.key(2, dice);
            self.w().store.writes_left = Some(0);
        }
        let _ = self.w().finish_typing();
        let held = self.w().typing_held().is_some();
        let (to, apart) = (dice.below(2), dice.below(2) == 0);
        if held && dice.below(2) == 0 {
            self.w().store.writes_left = None;
        }
        let w = self.w.as_mut().unwrap();
        match self.mover.go(w, to, apart) {
            Ok(()) => self.moved[usize::from(held)] += 1,
            Err(error) => {
                self.moved[2] += usize::from(held);
                self.refuse(&error);
            }
        }
        if !self.full {
            self.w().store.writes_left = None;
        }
    }

    fn say(&mut self) {
        let _ = self.w().finish_typing();
        let w = self.w.as_mut().unwrap();
        if let Err(error) = self.mover.say(w) {
            self.refuse(&error);
        }
    }

    fn refuse(&mut self, error: &Error) {
        assert!(matches!(error, Error::Storage(_)), "{error:?}");
        self.refused += 1;
    }

    fn rename(&mut self, to: usize) {
        let _ = self.w().finish_typing();
        match apply(self.w(), name(&to.to_string())) {
            Ok(_) => self.name = to.to_string(),
            Err(Error::NoChange) => {}
            Err(error) => self.refuse(&error),
        }
    }

    fn reopen(&mut self, spoil: bool) {
        let mut store = self.w.take().unwrap().into_store();
        store.read_fails_in = None;
        store.unreadable = None;
        self.unreadable &= !spoil;
        if self.unreadable {
            store.unreadable = Some(Document::Page(self.pages[0].page.clone()));
        }
        if spoil {
            self.spoil(&mut store);
        }
        self.w = Some(Workspace::open(store).unwrap());
    }

    fn spoil(&mut self, store: &mut Flaky) {
        let told = self.pages.remove(0);
        let mut without = Flaky {
            inner: store.inner.clone(),
            ..Flaky::default()
        };
        let draft = without.kept(KeptKind::Typing, "section").unwrap();
        let of = |draft: &String| draft.contains(told.page.as_str());
        if draft.as_ref().is_some_and(of) {
            let none = crate::Write::Keep {
                kind: KeptKind::Typing,
                id: "section".into(),
                value: None,
            };
            without.migrate(&[none]).unwrap();
            let mut w = Workspace::open(without).unwrap();
            let base = text_of(&mut w, &told.page, &told.block).unwrap();
            let new = told.text.iter().filter(|one| !base.contains(**one));
            let new: String = new.collect();
            if !new.is_empty() {
                self.recovered.push(new);
            }
        }
        store.inner.spoil(&Document::Page(told.page.clone()));
        self.lost.push(told.page);
    }

    fn check(&mut self, step: &str) {
        self.w().store.read_fails_in = None;
        let _ = self.w().finish_typing();
        let held = self.w().typing_held().is_some();
        assert!(
            !held || self.full || self.unreadable,
            "{step}: a working disk holds no draft"
        );
        let blocked = self.unreadable && self.w().store.unreadable.is_some();
        self.shown_held += usize::from(held);
        for at in 0..self.pages.len() {
            let (page, block) = (self.pages[at].page.clone(), self.pages[at].block.clone());
            if blocked && at == 0 && !self.w().is_loaded(&page) {
                continue;
            }
            let text = text_of(self.w(), &page, &block).unwrap();
            assert_eq!(text, String::from_iter(&self.pages[at].text), "{step}");
        }
        self.mover.check(self.w.as_mut().unwrap(), held, step);
        assert_eq!(self.w().name_and_icon().unwrap().0, self.name, "{step}");
        let all = crate::EntryQuery {
            limit: 20,
            ..query()
        };
        self.w().entries(&all).unwrap();
        let found = recovered(self.w());
        let mut texts: Vec<_> = found.into_iter().map(|one| one.2).collect();
        let mut wanted = self.recovered.clone();
        if held && texts.len() < wanted.len() {
            wanted.pop();
        }
        texts.sort();
        wanted.sort();
        assert_eq!(texts, wanted, "{step}");
    }
}

impl Model {
    fn state(&mut self) -> (Vec<String>, String, Vec<(usize, String, usize)>) {
        let at: Vec<_> = self
            .pages
            .iter()
            .map(|one| (one.page.clone(), one.block.clone()))
            .collect();
        let text = |(page, block): &(PageId, BlockId)| text_of(self.w(), page, block).unwrap();
        let texts = at.iter().map(text).collect();
        let row = self.mover.shown(self.w.as_mut().unwrap());
        (texts, self.w().name_and_icon().unwrap().0, row)
    }

    fn step_back_and_forth(&mut self, steps: usize) -> usize {
        let mut states = vec![self.state()];
        for _ in 0..steps {
            match self.w().undo(&owner()) {
                Ok(None) | Err(Error::MovedSince(_)) => break,
                undone => drop(undone.unwrap()),
            }
            if self.pages.iter().any(|one| {
                let w = self.w.as_mut().unwrap();
                !w.page_lives(&one.page).unwrap() || text_of(w, &one.page, &one.block).is_none()
            }) {
                self.w().redo(&owner()).unwrap().unwrap();
                break;
            }
            states.push(self.state());
        }
        let stepped = states.len() - 1;
        for state in states.into_iter().rev().skip(1) {
            self.w().redo(&owner()).unwrap().unwrap();
            assert_eq!(self.state(), state);
        }
        stepped
    }
}

pub(super) fn typed_on((page, block): (PageId, BlockId), edit: SectionEdit) -> Request {
    Request {
        actor: owner(),
        origin: Origin::Ui,
        mutation: Mutation::EditSection {
            page,
            block,
            edits: vec![edit],
        },
    }
}

fn name(to: &str) -> Mutation {
    Mutation::RenameWorkspace { name: to.into() }
}

fn query() -> crate::EntryQuery {
    crate::EntryQuery {
        page: None,
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 1_000,
    }
}

#[test]
fn no_order_of_failures_loses_doubles_or_hides_what_was_acknowledged() {
    let (mut refused, mut held, mut recovered, mut stepped) = (0, 0, 0, 0);
    let mut moved = [0; 3];
    for seed in 0..36 {
        let mut dice = wander::Dice(seed);
        let mut model = Model::new();
        for at in 0..60 {
            model.now += [50, 100, 100, 100, 1_500][dice.below(5)];
            if dice.below(8) == 0 {
                model.full = !model.full;
            }
            let left = model.full.then(|| dice.below(3));
            model.w().store.writes_left = left;
            model.w().store.read_fails_in = (dice.below(4) == 0).then(|| dice.below(6));
            let kind = dice.below(30);
            let step = format!("seed {seed}, step {at}, kind {kind}");
            match kind {
                0 => model.rename(at),
                1 => model.reopen(false),
                2 => {
                    let _ = model.w().finish_typing();
                    model.reopen(false);
                }
                3 => {
                    model.w().store.writes_left = None;
                    model.reopen(true);
                    model.w().finish_typing().unwrap();
                    model.add_page();
                    model.full = false;
                }
                4 => {
                    let now = model.w().docs.keys().cloned().collect::<Vec<_>>();
                    let pages = now
                        .into_iter()
                        .filter(|one| matches!(one, Document::Page(_)));
                    for page in pages {
                        if model.w().typing.is_none() {
                            model.w().docs.remove(&page);
                        }
                    }
                }
                20 if model.unreadable => {
                    model.unreadable = false;
                    model.w().store.unreadable = None;
                }
                20 => {
                    model.unreadable = true;
                    model.reopen(false);
                }
                21..=23 => model.move_row(&mut dice),
                24 => model.say(),
                25 => model.key_on_a_closed_page(at),
                _ => model.key([0, 0, 0, 0, 0, 1, 2, 2][dice.below(8)], &mut dice),
            }
            if dice.below(3) == 0 {
                model.check(&step);
            }
        }
        (model.full, model.unreadable) = (false, false);
        model.w().store.writes_left = None;
        model.w().store.unreadable = None;
        model.check(&format!("seed {seed}, end"));
        stepped += model.step_back_and_forth(8);
        model.reopen(false);
        model.check(&format!("seed {seed}, reopened"));
        refused += model.refused;
        held += model.shown_held;
        recovered += model.recovered.len();
        for (all, own) in moved.iter_mut().zip(model.moved) {
            *all += own;
        }
    }
    assert!(
        refused > 25 && held > 25 && recovered > 12 && stepped > 75,
        "{refused} {held} {recovered} {stepped}"
    );
    assert!(moved.iter().all(|times| *times > 5), "{moved:?}");
}

#[test]
fn a_key_that_ends_a_stretch_waits_for_one_write() {
    let mut desk = Desk::with("one");
    let area = desk.w.areas().unwrap()[0].id.clone();
    let other = commands::page_in(&mut desk.w, &area, "Other");
    let (there, _) = add_text(&mut desk.w, &other, None, "");
    desk.keys(1, "ab");
    desk.w.store.writes_left = Some(1);
    desk.key(letters(6, 0, "!")).unwrap();
    assert_eq!((desk.text().as_str(), desk.typed().len()), ("abone!", 1));
    let (page, block) = (desk.page.clone(), desk.block.clone());
    (desk.page, desk.block) = (other, there);
    desk.w.store.writes_left = Some(1);
    desk.key(letters(1, 0, "x")).unwrap();
    assert_eq!((desk.text().as_str(), desk.typed().len()), ("x", 2));
    let mut desk = desk.reopened();
    assert_eq!((desk.text().as_str(), desk.typed().len()), ("x", 3));
    (desk.page, desk.block) = (page, block);
    assert_eq!(desk.text(), "abone!");
}

#[test]
fn a_refused_key_answers_at_once_and_the_typing_goes_on() {
    let mut desk = Desk::with("");
    desk.keys(1, "ab");
    assert_eq!(desk.key(letters(3, 5, "")), Err(Error::OutOfRange));
    assert_eq!(desk.key(letters(3, usize::MAX, "")), Err(Error::OutOfRange));
    assert_eq!(desk.key(letters(3, 0, "")), Err(Error::NoChange));
    desk.w.store.writes_left = Some(0);
    let full = desk.key(letters(3, 0, "x"));
    assert!(matches!(full, Err(Error::Storage(_))), "{full:?}");
    desk.w.store.writes_left = None;
    assert_eq!(desk.text(), "ab");
    desk.keys(3, "c");
    desk.w.finish_typing().unwrap();
    assert_eq!(desk.text(), "abc");
    assert_eq!(desk.typed().len(), 1);
    let agent = commands::agent(&mut desk.w, Template::CanView.id());
    let mutation = Mutation::EditSection {
        page: desk.page.clone(),
        block: desk.block.clone(),
        edits: vec![letters(1, 0, "x")],
    };
    let request = Request {
        actor: agent,
        origin: Origin::Ui,
        mutation,
    };
    let applied = desk.w.type_into(request);
    assert!(desk.w.typing.is_none(), "only the owner's typing is joined");
    drop(applied);
    assert_eq!(desk.text(), "abc");
}

#[test]
fn a_pause_between_versions_lasts_until_typing_begins() {
    let save_points = |pause: i64| {
        let mut desk = Desk::with("");
        desk.keys(1, "a");
        desk.w.finish_typing().unwrap();
        desk.now += pause - 100;
        desk.keys(2, "bcdef");
        desk.w.finish_typing().unwrap();
        assert_eq!(desk.typed().len(), 2);
        let versions = desk.w.versions(&desk.page).unwrap();
        versions.iter().filter(|one| one.save_point).count()
    };
    assert_eq!(save_points(crate::SAVE_POINT_GAP_MS - 1), 0);
    assert_eq!(save_points(crate::SAVE_POINT_GAP_MS), 1);
}

#[test]
fn a_stretch_ends_with_its_place_a_rest_ten_seconds_or_four_kilobytes() {
    let ended = |then: &dyn Fn(&mut Desk)| {
        let mut desk = Desk::with("one two");
        desk.keys(1, "ab");
        then(&mut desk);
        desk.w.finish_typing().unwrap();
        desk.typed().len()
    };
    assert_eq!(ended(&|desk| desk.keys(3, "c")), 1);
    let after = |desk: &mut Desk| {
        desk.key(letters(3, 1, "")).unwrap();
        assert_eq!(desk.text(), "abne two");
    };
    assert_eq!(ended(&after), 1);
    assert_eq!(ended(&|desk| desk.keys(6, "c")), 2);
    let rest = |ms: i64| {
        move |desk: &mut Desk| {
            desk.now += ms - 100;
            desk.keys(3, "c");
        }
    };
    assert_eq!(ended(&rest(1_000)), 1);
    assert_eq!(ended(&rest(1_001)), 2);
    assert_eq!(ended(&rest(-1)), 2, "a clock set back ends it");
    assert_eq!(ended(&|desk| desk.keys(3, &"c".repeat(98))), 1);
    assert_eq!(ended(&|desk| desk.keys(3, &"c".repeat(99))), 2);
    let long = |desk: &mut Desk| drop(desk.key(letters(3, 0, &"c".repeat(4_096))).unwrap());
    assert_eq!(ended(&long), 2);
    let elsewhere = |desk: &mut Desk| {
        let (block, _) = {
            desk.w.finish_typing().unwrap();
            add_text(&mut desk.w, &desk.page, None, "")
        };
        desk.keys(3, "c");
        desk.block = block;
        desk.keys(1, "d");
    };
    assert_eq!(ended(&elsewhere), 3);
}

#[test]
fn a_page_without_room_refuses_the_key_itself() {
    let mut desk = Desk::with("");
    desk.w.page_bytes = 1;
    assert_eq!(desk.key(letters(1, 0, "a")), Err(Error::TooLarge));
    assert_eq!((desk.text(), desk.draft()), (String::new(), None));
}

struct Pair {
    joined: Desk,
    single: Desk,
    agents: [Actor; 2],
}

impl Pair {
    fn both<T: PartialEq + std::fmt::Debug>(&mut self, step: impl Fn(&mut Desk, &Actor) -> T) -> T {
        let joined = step(&mut self.joined, &self.agents[0]);
        let single = step(&mut self.single, &self.agents[1]);
        self.single.w.finish_typing().unwrap();
        assert_eq!(joined, single);
        joined
    }

    fn shown(&mut self) -> usize {
        self.both(|desk, _| {
            let section = desk.w.section(&desk.page, &desk.block).unwrap().unwrap();
            section.into_iter().map(|one| one.runs).collect::<Vec<_>>()
        });
        self.joined.text().encode_utf16().count()
    }
}

#[test]
fn joined_typing_reads_and_undoes_like_one_action_per_key() {
    let (mut undone, mut redone, mut fewer) = (0, 0, 0);
    for seed in 0..60 {
        let mut dice = wander::Dice(seed);
        let [mut joined, mut single] = [Desk::with("one 🙂 two"), Desk::with("one 🙂 two")];
        let agents = [&mut joined, &mut single]
            .map(|desk| commands::agent(&mut desk.w, Template::CanManage.id()));
        let mut pair = Pair {
            joined,
            single,
            agents,
        };
        let mut caret = 1;
        for _ in 0..60 {
            let length = pair.shown() + 1;
            caret = caret.min(length);
            let steps = |applied: Result<Option<Applied>, Error>| applied.map(|one| one.is_some());
            match dice.below(16) {
                0 => caret = 1 + dice.below(length),
                1 => {
                    let rest = [500, 950, 2_500, 3_500, 9_000][dice.below(5)];
                    pair.both(|desk, _| desk.now += rest);
                }
                2 => {
                    let stepped = pair.both(|desk, _| {
                        desk.w.finish_typing().unwrap();
                        steps(desk.w.undo(&owner()))
                    });
                    undone += usize::from(stepped == Ok(true));
                }
                3 => {
                    let stepped = pair.both(|desk, _| {
                        desk.w.finish_typing().unwrap();
                        steps(desk.w.redo(&owner()))
                    });
                    redone += usize::from(stepped == Ok(true));
                }
                4 => {
                    pair.both(|desk, agent| {
                        desk.w.finish_typing().unwrap();
                        let edit = Mutation::EditSection {
                            page: desk.page.clone(),
                            block: desk.block.clone(),
                            edits: vec![letters(1, 0, "agent ")],
                        };
                        apply_as(&mut desk.w, agent, edit).is_ok()
                    });
                }
                5..8 => {
                    let delete = 1 + dice.below(2);
                    let back = dice.below(3) > 0;
                    let at = if back {
                        caret.saturating_sub(delete)
                    } else {
                        caret
                    };
                    let gone = pair.both(|desk, _| desk.key(letters(at, delete, "")).is_ok());
                    caret = if gone { at } else { caret };
                }
                kind => {
                    let key = ["a", "b", " ", "é", "🙂"][dice.below(5)];
                    let marks = [vec![], vec![TextMark::Bold]][dice.below(2)].clone();
                    let edit = match kind {
                        8 => Insert {
                            at: caret,
                            text: key.into(),
                            marks,
                        },
                        9 => letters(caret, 1, key),
                        _ => letters(caret, 0, key),
                    };
                    let mut edits = vec![edit];
                    if kind == 10 {
                        edits.push(letters(1 + dice.below(length), dice.below(2), "z"));
                    }
                    let typed = pair.both(|desk, _| desk.edits(edits.clone()).is_ok());
                    caret += if typed { key.encode_utf16().count() } else { 0 };
                }
            }
        }
        pair.shown();
        pair.both(|desk, _| desk.w.finish_typing().unwrap());
        let entries = |desk: &mut Desk| {
            let entries = desk.w.entries(&query()).unwrap().entries;
            let line = |entry: &crate::Entry| (entry.title.clone(), entry.undone, entry.revertable);
            entries.iter().map(line).collect::<Vec<_>>()
        };
        pair.both(|desk, _| entries(desk));
        let count = [&mut pair.joined, &mut pair.single].map(|desk| desk.typed().len());
        fewer += usize::from(count[0] < count[1]);
        pair.joined = pair.joined.reopened();
        pair.shown();
    }
    assert!(
        undone > 60 && redone > 10 && fewer == 60,
        "{undone} {redone} {fewer}"
    );
}

#[test]
fn many_insertions_at_once_take_work_in_proportion_to_their_text() {
    let mut desk = Desk::with("");
    desk.key(letters(1, 0, "x")).unwrap();
    let edits = (0..256).map(|n| letters(2 + 2 * n, 0, "🦀")).collect();
    let (done, scanned) = work_of(|| desk.edits(edits));
    done.unwrap();
    let text = format!("x{}", "🦀".repeat(256));
    assert_eq!(desk.text(), text);
    assert!(desk.draft().is_some());
    assert!(scanned <= 8 * text.len(), "{scanned} bytes");
}
