use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use automerge::transaction::Transactable;
use automerge::{ChangeHash, ROOT};
use liquid_app_runtime::{at_most, until};
use liquid_channel::{APP_WAIT, Failure};
use serde_json::Value;

use crate::agent::AGENTS;
use crate::agent_grant::GRANTS;
use crate::app::{ENTRY, put_connections};
use crate::app_check::AppCheck;
use crate::app_copy::CopySource;
use crate::app_files::{AppFiles, put_files};
use crate::revision_changes::written_paths;
use crate::role::{PROTECTED, ROLES};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{Action, BlockId, Document, Error, Mutation, Operation, PageId};

pub const MAX_CHECK_SESSIONS: usize = 8;
const RIGHTS: [&str; 4] = [ROLES, AGENTS, GRANTS, PROTECTED];

type Key = (String, BlockId);

static TURNS: AtomicU64 = AtomicU64::new(1);

struct Held {
    draft: Option<String>,
    turn: u64,
    held: Arc<()>,
    session: Option<AppCheck>,
}

#[derive(Default)]
pub(crate) struct Checks {
    held: HashMap<Key, Held>,
    drawn: Vec<(String, Arc<()>)>,
}

pub(crate) fn no_check() -> Failure {
    Failure::new(
        "no_check",
        "Run app check first; a draft edit, a grant decision or a change of a Role or a protection ends a check.",
    )
}

fn busy() -> Failure {
    Failure::new("busy", "The App's check still runs. Try again.")
}

impl Checks {
    fn begin(&mut self, key: &Key, draft: Option<String>) -> (u64, Weak<()>) {
        self.held.remove(key);
        while self.held.len() >= MAX_CHECK_SESSIONS {
            let oldest = self.held.iter().min_by_key(|(_, held)| held.turn);
            let Some(oldest) = oldest.map(|(key, _)| key.clone()) else {
                break;
            };
            self.held.remove(&oldest);
        }
        let turn = TURNS.fetch_add(1, Ordering::Relaxed);
        let held = Arc::new(());
        let granted = Arc::downgrade(&held);
        let session = None;
        let held = Held {
            draft,
            turn,
            held,
            session,
        };
        self.held.insert(key.clone(), held);
        (turn, granted)
    }

    pub(crate) fn ready(&self, key: &Key) -> Result<(&AppCheck, Option<&str>), Failure> {
        let held = self.held.get(key).ok_or_else(no_check)?;
        Ok((
            held.session.as_ref().ok_or_else(busy)?,
            held.draft.as_deref(),
        ))
    }

    fn take(&mut self, key: &Key) -> Result<(u64, Weak<()>, AppCheck), Failure> {
        let held = self.held.get_mut(key).ok_or_else(no_check)?;
        let session = held.session.take().ok_or_else(busy)?;
        Ok((held.turn, Arc::downgrade(&held.held), session))
    }

    fn put_back(&mut self, key: &Key, turn: u64, session: AppCheck) -> Result<(), Failure> {
        let held = self.held.get_mut(key).filter(|held| held.turn == turn);
        held.ok_or_else(no_check)?.session = Some(session);
        Ok(())
    }
}

pub(crate) fn ended(granted: Weak<()>) -> impl Fn() -> bool + Clone + Send + Sync + 'static {
    move || granted.strong_count() == 0
}

enum Work {
    Open(Box<CopySource>),
    Press(Box<AppCheck>, u64, Option<String>),
}

pub struct CheckRun {
    key: Key,
    turn: u64,
    granted: Weak<()>,
    work: Work,
}

pub struct CheckDone {
    key: Key,
    turn: u64,
    session: Result<AppCheck, Error>,
    pressed: Result<(), Error>,
}

impl CheckRun {
    pub fn run(self) -> CheckDone {
        self.run_within(APP_WAIT)
    }

    pub fn run_within(self, wait: Duration) -> CheckDone {
        let work = || match self.work {
            Work::Open(copy) => (AppCheck::open(*copy), Ok(())),
            Work::Press(mut session, handler, value) => {
                let pressed = session.press(handler, value);
                (Ok(*session), pressed)
            }
        };
        let (session, pressed) = until(ended(self.granted), || at_most(wait, work));
        CheckDone {
            key: self.key,
            turn: self.turn,
            session,
            pressed,
        }
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn begin_check(
        &mut self,
        key: Key,
        copy: CopySource,
        draft: Option<String>,
    ) -> CheckRun {
        self.end_unlive_checks();
        let (turn, granted) = self.checks.begin(&key, draft);
        CheckRun {
            turn,
            granted,
            key,
            work: Work::Open(Box::new(copy)),
        }
    }

    pub(crate) fn begin_press(
        &mut self,
        key: Key,
        handler: u64,
        value: Option<String>,
    ) -> Result<CheckRun, Failure> {
        let (turn, granted, session) = self.checks.take(&key)?;
        Ok(CheckRun {
            key,
            turn,
            granted,
            work: Work::Press(Box::new(session), handler, value),
        })
    }

    pub fn end_check(&mut self, done: CheckDone) -> Result<Value, Failure> {
        self.end_unlive_checks();
        let session = match done.session {
            Ok(session) => session,
            Err(error) => {
                self.checks.held.retain(|_, held| held.turn != done.turn);
                return Err(error.into());
            }
        };
        let report = session.report();
        self.checks.put_back(&done.key, done.turn, session)?;
        done.pressed?;
        Ok(report)
    }

    pub(crate) fn begin_drawing(&mut self, thread: String) -> Weak<()> {
        let drawn = &mut self.checks.drawn;
        drawn.retain(|(_, held)| Arc::weak_count(held) > 0);
        let held = Arc::new(());
        let granted = Arc::downgrade(&held);
        drawn.push((thread, held));
        granted
    }

    pub(crate) fn end_checks(&mut self, block: &BlockId) {
        self.checks.held.retain(|(_, known), _| known != block);
    }

    fn reverts_rights(&mut self, changes: &[(Document, ChangeHash)]) -> bool {
        changes.iter().any(|(document, hash)| {
            matches!(document, Document::Workspace | Document::Area(_))
                && self.docs.get_mut(document).is_none_or(|loaded| {
                    let paths = written_paths(&mut loaded.doc, hash);
                    paths.iter().flatten().any(|key| RIGHTS.contains(&&**key))
                })
        })
    }

    pub(crate) fn end_checks_after(&mut self, action: &Action) {
        let ends = match &action.operation {
            Operation::Revert { .. } => self.reverts_rights(&action.changes),
            Operation::Mutation(mutation) => matches!(
                mutation,
                Mutation::SetRole { .. }
                    | Mutation::RemoveRole { .. }
                    | Mutation::SetAgentRole { .. }
                    | Mutation::ProtectTable { .. }
                    | Mutation::UnprotectTable { .. }
                    | Mutation::ProtectPage { .. }
                    | Mutation::UnprotectPage { .. }
                    | Mutation::ProtectSource { .. }
                    | Mutation::UnprotectSource { .. }
            ),
            _ => false,
        };
        if ends {
            self.checks.held.clear();
            self.checks.drawn.clear();
        }
    }

    pub(crate) fn end_thread_checks(&mut self, thread: &str) {
        self.checks.held.retain(|(known, _), _| known != thread);
        self.checks.drawn.retain(|(known, _)| known != thread);
    }

    pub(crate) fn end_unlive_checks(&mut self) {
        let held = self.checks.held.keys().map(|(thread, _)| thread);
        let threads = held.chain(self.checks.drawn.iter().map(|(thread, _)| thread));
        let threads: HashSet<String> = threads.cloned().collect();
        for thread in threads {
            if !matches!(self.live_agent_grant(&thread), Ok(Some(_))) {
                self.end_thread_checks(&thread);
            }
        }
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn check_fork(
        &mut self,
        page: &PageId,
        block: &BlockId,
        entry: &str,
        files: &AppFiles,
        bindings: &BTreeMap<String, BlockId>,
    ) -> Result<Vec<(Document, Vec<u8>)>, Error> {
        let app = Document::App(block.clone());
        let mut copy = self.app_doc(block)?.fork();
        copy.put(ROOT, ENTRY, entry)?;
        put_files(&mut copy, &ROOT, files)?;
        put_connections(&mut copy, &ROOT, bindings)?;
        let mut documents = vec![(app, copy.save())];
        let area = self.area_of(page)?;
        let tables = self
            .app_tables(block)?
            .into_iter()
            .chain(bindings.values().cloned());
        let mut shown = vec![
            Document::Workspace,
            Document::Page(page.clone()),
            Document::Area(area),
        ];
        shown.extend(tables.map(Document::Table));
        for document in shown {
            let bytes = self.doc(&document)?.save();
            documents.push((document, bytes));
        }
        Ok(documents)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_turn_is_never_numbered_again_by_another_workspace() {
        let key: Key = ("thread".into(), BlockId::stored("app"));
        let [first, second] =
            [Checks::default(), Checks::default()].map(|mut checks| checks.begin(&key, None).0);
        assert!(first < second);
    }
}
