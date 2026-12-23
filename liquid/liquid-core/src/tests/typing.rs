use super::*;
use crate::SectionEdit::{Insert, Splice};
use crate::{KeptKind, Operation, SectionEdit, TextMark};

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

fn letters(at: usize, delete: usize, insert: &str) -> SectionEdit {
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
        Self {
            w: Workspace::open(store).unwrap(),
            ..self
        }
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
    assert_eq!(desk.w.finish_typing().unwrap(), []);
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
        for left in 0.. {
            let mut desk = Desk::with("|");
            desk.w.store.writes_left = Some(left);
            let mut kept = 0;
            for edit in &edits {
                if desk.key(edit.clone()).is_err() {
                    break;
                }
                kept += 1;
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
    assert_eq!(stops, 16);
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
        let full = desk.w.finish_typing();
        assert!(matches!(full, Err(Error::Storage(_))), "{full:?}");
    }
    desk.w.store.writes_left = None;
    desk.keys(3, "c");
    assert_eq!(desk.typed().len(), 1);
    assert_eq!(desk.text(), "abc");
    desk.w.finish_typing().unwrap();
    assert_eq!((desk.text().as_str(), desk.typed().len()), ("abc", 2));
}

#[test]
fn a_draft_whose_page_is_unreadable_comes_back_as_a_page_of_its_own() {
    for spoiled in [true, false] {
        let mut desk = Desk::with("");
        desk.keys(1, "# kept *as is*");
        let mut store = desk.w.into_store();
        let document = Document::Page(desk.page.clone());
        if spoiled {
            store.inner.spoil(&document);
        } else {
            store.unreadable = Some(document);
        }
        let mut w = Workspace::open(store).unwrap();
        let area = w.areas().unwrap()[0].id.clone();
        let pages = w.pages(&area).unwrap();
        let found = pages.iter().find(|page| page.title == "Recovered text");
        let page = found.unwrap().id.clone();
        let shown = w.views(&page, 0, 10).unwrap();
        let text = text_of(&mut w, &page, &shown[0].block).unwrap();
        assert_eq!(text, "# kept *as is*");
        assert_eq!(w.store.kept(KeptKind::Typing, "section").unwrap(), None);
        let count = pages.len();
        let mut w = Workspace::open(w.into_store()).unwrap();
        assert_eq!(w.pages(&area).unwrap().len(), count);
    }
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
fn a_stretch_ends_with_its_place_a_rest_ten_seconds_or_four_kilobytes() {
    let ended = |then: &dyn Fn(&mut Desk)| {
        let mut desk = Desk::with("one two");
        desk.keys(1, "ab");
        then(&mut desk);
        desk.w.finish_typing().unwrap();
        desk.typed().len()
    };
    assert_eq!(ended(&|desk| desk.keys(3, "c")), 1);
    assert_eq!(ended(&|desk| drop(desk.key(letters(3, 1, "")))), 1);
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
            let all = crate::EntryQuery {
                page: None,
                actor: None,
                origin: None,
                before: None,
                block: None,
                agents: false,
                to_review: false,
                limit: 1_000,
            };
            let entries = desk.w.entries(&all).unwrap().entries;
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
