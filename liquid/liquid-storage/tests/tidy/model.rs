use std::collections::HashSet;
use std::fs;

use liquid_core::{
    Action, ActionId, Actor, AgentProfileId, Commit, Document, Error, MemoryStore, Mutation,
    Operation, Origin, PageId, Permission, PersonId, RevertKind, Store, Unopened, Workspace, Write,
};
use liquid_storage::Sqlite;

use super::count;
use crate::common::{KEY, owner};
use crate::{keyed, path, store};

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }

    fn some<T: Clone>(&mut self, all: &[T], most: usize) -> Vec<T> {
        let many = 1 + self.below(most);
        (0..many)
            .map(|_| all[self.below(all.len())].clone())
            .collect()
    }
}

#[derive(Debug, Default)]
struct Done {
    packs: usize,
    packed_redacted: usize,
    packed_twice: usize,
    overtaken: usize,
    replaced: usize,
    refused_handles: usize,
    reopened: usize,
}

struct Twins {
    tidied: Option<Sqlite>,
    plain: MemoryStore,
    documents: Vec<Document>,
    sample: Action,
    ids: Vec<ActionId>,
    packed: HashSet<ActionId>,
    dice: Dice,
    done: Done,
}

fn scribe() -> Actor {
    Actor::Agent {
        profile: AgentProfileId::new("scribe"),
        for_person: PersonId::new("observer"),
        host: String::new(),
        host_name: String::new(),
        thread: "thread".into(),
    }
}

impl Twins {
    fn both<T: PartialEq + std::fmt::Debug>(
        &mut self,
        run: impl Fn(&mut dyn Store) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let found = run(self.tidied.as_mut().unwrap());
        assert_eq!(found, run(&mut self.plain));
        found
    }

    fn action(&mut self) -> Action {
        let operation = match self.dice.below(8) {
            0 if !self.ids.is_empty() => Operation::Revert {
                reverted: self.dice.some(&self.ids, 3),
                kind: RevertKind::Revert,
                copied: Vec::new(),
                passed: self.dice.some(&self.ids, 2),
                purged: false,
            },
            1 if !self.ids.is_empty() => Operation::Keep {
                kept: self.dice.some(&self.ids, 3),
            },
            _ => {
                let long = if self.dice.below(60) == 0 { 60_000 } else { 1 };
                Operation::Mutation(Mutation::RenamePage {
                    page: PageId::new().unwrap(),
                    title: "secret".repeat(long),
                })
            }
        };
        let mut documents = self.dice.some(&self.documents, 3);
        documents.sort_by_key(Document::key);
        documents.dedup();
        let hash = self.sample.changes[0].1;
        Action {
            id: ActionId::new().unwrap(),
            actor: [owner(), scribe()][self.dice.below(2)].clone(),
            origin: Origin::Ui,
            permission: Permission::Owner,
            operation,
            changes: documents.into_iter().map(|one| (one, hash)).collect(),
            heads: Vec::new(),
            at: 7,
            began: None,
            approver: None,
            quiet: false,
            turn: None,
        }
    }

    fn write(&mut self, redact: Vec<Action>) {
        let action = self.action();
        let appended = |(document, _): &(Document, _)| Write::Append {
            document: document.clone(),
            chunk: action.id.as_str().as_bytes().to_vec(),
        };
        let commit = Commit {
            writes: action.changes.iter().map(appended).collect(),
            action: &action,
            index: Vec::new(),
            redact,
        };
        self.both(|store| store.commit(&commit)).unwrap();
        self.ids.push(action.id);
    }

    fn packed(&self, ids: &[ActionId]) -> usize {
        ids.iter().filter(|id| self.packed.contains(id)).count()
    }

    fn reopen(&mut self) {
        self.tidied = None;
        let ids: String = keyed()
            .query_row(
                "SELECT group_concat(lower(hex(id)), ' ') FROM packed_actions",
                [],
                |row| row.get::<_, Option<String>>(0),
            )
            .unwrap()
            .unwrap_or_default();
        let ids = ids.split_whitespace().map(ActionId::parse);
        self.packed = ids.map(Option::unwrap).collect();
        self.tidied = Some(store());
    }

    fn redact(&mut self) {
        let chosen = self.dice.some(&self.ids, 12);
        self.done.packed_redacted += self.packed(&chosen);
        let known = self.both(|store| store.actions(&chosen)).unwrap();
        let redacted = known.into_iter().map(|action| Action {
            operation: Operation::Purged {
                kind: "RenamePage".into(),
            },
            changes: action.changes.into_iter().skip(1).collect(),
            ..action
        });
        self.write(redacted.collect());
    }

    fn write_twice(&mut self) {
        let known = self.dice.some(&self.ids, 1).remove(0);
        self.done.packed_twice += self.packed(std::slice::from_ref(&known));
        let action = Action {
            id: known,
            ..self.action()
        };
        let document = self.documents[0].clone();
        let commit = Commit {
            action: &action,
            writes: vec![Write::Remove { document }],
            index: Vec::new(),
            redact: Vec::new(),
        };
        self.both(|store| store.commit(&commit)).unwrap_err();
    }

    fn replace(&mut self) {
        let document = self.dice.some(&self.documents, 1).remove(0);
        let chunks = self.both(|store| store.chunks(&document)).unwrap();
        let overtaken = self.dice.below(3) == 0;
        while overtaken && self.plain.chunks(&document).unwrap() == chunks {
            self.write(Vec::new());
        }
        let snapshot = chunks.concat();
        let replaced = self
            .both(|store| store.replace(&document, &chunks, snapshot.clone()))
            .unwrap();
        let later = self.plain.chunks(&document).unwrap().len() - 1;
        assert_eq!(replaced, Some(later));
        assert_eq!(later > 0, overtaken);
        self.done.replaced += usize::from(!overtaken);
        self.done.overtaken += usize::from(overtaken);
    }

    fn tidy(&mut self) {
        let packed = self.tidied.as_mut().unwrap().tidy().unwrap();
        self.done.packs += usize::from(packed);
    }

    fn open_again(&mut self) {
        if self.done.refused_handles == 0 && self.dice.below(2) == 0 {
            let held = Sqlite::open(&path(), &KEY).err();
            assert_eq!(held, Some(Error::Unopened(Unopened::Held)));
            self.done.refused_handles += 1;
            return;
        }
        self.reopen();
        self.done.reopened += 1;
    }

    fn compare(&mut self, everything: bool) {
        let documents = self.dice.some(&self.documents, 4);
        let before = match self.dice.below(3) {
            0 => None,
            _ => Some(self.dice.some(&self.ids, 1).remove(0)),
        };
        let limit = [0, 1, 7, 300, usize::MAX][self.dice.below(5)];
        let limit = if everything { usize::MAX } else { limit };
        let before = before.filter(|_| !everything);
        let before = before.as_ref();
        let named = self.dice.some(&self.ids, 5);
        self.both(|store| store.history(before, limit)).unwrap();
        self.both(|store| store.history_of(&documents, before, limit))
            .unwrap();
        self.both(|store| store.history_strict(Some(&documents), before, limit))
            .unwrap();
        if let Some(before) = before {
            self.both(|store| {
                let mut newest = store.newest_of(&documents, before)?;
                newest.sort_by_key(|(document, _)| document.key());
                Ok(newest)
            })
            .unwrap();
        }
        self.both(|store| store.actions(&named)).unwrap();
        self.both(|store| store.action(&named[0])).unwrap();
        self.both(|store| store.targeting(&named)).unwrap();
        self.both(|store| store.review_ids()).unwrap();
        self.both(|store| store.unreadable_after(&named)).unwrap();
        self.both(|store| {
            let mut loose = store.loose()?;
            loose.sort_by_key(Document::key);
            Ok(loose)
        })
        .unwrap();
        for document in documents {
            self.both(|store| store.chunks(&document)).unwrap();
        }
    }
}

#[test]
fn a_tidied_store_answers_as_one_that_never_packs() {
    let pages = (0..12).map(|_| Document::Page(PageId::new().unwrap()));
    let made = Workspace::create(PersonId::new("observer"), MemoryStore::default()).unwrap();
    let mut twins = Twins {
        sample: made.into_store().history(None, 1).unwrap().remove(0),
        tidied: Some(store()),
        plain: MemoryStore::default(),
        documents: pages.collect(),
        ids: Vec::new(),
        packed: HashSet::new(),
        dice: Dice(7),
        done: Done::default(),
    };
    let drawing = twins.documents[0].clone();
    let drawn = |_| Write::Append {
        document: drawing.clone(),
        chunk: vec![7; 400_000],
    };
    let mut drawn: Vec<Write> = (0..3).map(drawn).collect();
    drawn.push(Write::Append {
        document: Document::Workspace,
        chunk: vec![7],
    });
    twins.both(|store| store.migrate(&drawn)).unwrap();
    for _ in 0..500 {
        twins.write(Vec::new());
    }
    for _ in 0..260 {
        let step = twins.dice.below(10);
        match step {
            0 => twins.tidy(),
            1 => twins.redact(),
            2 => twins.write_twice(),
            3 => twins.replace(),
            4 => twins.open_again(),
            _ => (0..5).for_each(|_| twins.write(Vec::new())),
        }
        twins.compare(step < 2);
    }
    let done = &twins.done;
    assert!(
        [
            done.packs > 2,
            done.packed_redacted > 20,
            done.packed_twice > 4,
            done.overtaken > 4,
            done.replaced > 8,
            done.refused_handles == 1,
            done.reopened > 4,
        ] == [true; 7],
        "{done:?}"
    );
    twins.tidied = None;
    assert!(count("SELECT count(*) FROM actions WHERE length(record) > 300000") > 2);
    assert!(count("SELECT max(size) FROM packs") < 300_000);
    fs::remove_file(path()).unwrap();
}
