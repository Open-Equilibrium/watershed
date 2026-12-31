use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::agent::scope_of;
use crate::revision::joins;
use crate::role::Scope;
use crate::store::Store;
use crate::{
    Action, ActionId, Actor, Document, Error, Mutation, Operation, PageId, Workspace, agent_grant,
};

const RECENT: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTurn {
    pub run: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<ActionId>,
}

impl AgentTurn {
    pub(crate) fn begun_by(self, action: &ActionId) -> Self {
        Self {
            first: self.first.or_else(|| Some(action.clone())),
            ..self
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnPlace {
    pub at: Document,
    pub name: String,
    pub made: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryTurn {
    pub id: ActionId,
    pub place: TurnPlace,
    pub changes: usize,
    pub pages: usize,
    pub tables: usize,
}

fn changes_in(newest_first: &[Action]) -> usize {
    let joined = newest_first.windows(2);
    let joined = joined.filter(|pair| joins(&pair[0], &pair[1], true));
    let asked = newest_first.iter();
    let asked = asked.filter(|action| matches!(action.operation, Operation::Proposed { .. }));
    let allowed = newest_first
        .iter()
        .filter(|action| action.approver.is_some());
    newest_first.len() - joined.count() - asked.count().min(allowed.count())
}

fn makes_page(mutation: &Mutation) -> bool {
    matches!(
        mutation,
        Mutation::CreatePage { .. }
            | Mutation::CreatePageFrom { .. }
            | Mutation::DuplicatePage { .. }
            | Mutation::ImportMarkdown { .. }
    )
}

fn makes_table(mutation: &Mutation) -> bool {
    matches!(
        mutation,
        Mutation::CreateTable { .. }
            | Mutation::AddDatabaseBlock { .. }
            | Mutation::DuplicateTable { .. }
    )
}

pub(crate) fn turn_of(action: &Action) -> Option<&ActionId> {
    let turn = action.turn.as_ref()?;
    Some(turn.first.as_ref().unwrap_or(&action.id))
}

fn thread_of(actor: &Actor) -> Option<String> {
    match actor {
        Actor::Agent { host, thread, .. } => Some(agent_grant::key(host, thread)),
        Actor::App { caller, .. } => thread_of(caller),
        Actor::Person(_) | Actor::Automation(_) => None,
    }
}

impl<S: Store> Workspace<S> {
    pub fn in_turn(&mut self, run: Option<String>) {
        self.turn = run.map(|run| AgentTurn { run, first: None });
    }

    pub(crate) fn turn_for(&mut self, actor: &Actor) -> Result<Option<AgentTurn>, Error> {
        let (Some(turn), Some(thread)) = (self.turn.clone(), thread_of(actor)) else {
            return Ok(None);
        };
        if turn.first.is_some() {
            return Ok(Some(turn));
        }
        if !self.turns.contains_key(&thread) {
            let recent = self.store.history(None, RECENT)?.into_iter();
            let known = recent.filter(|action| thread_of(&action.actor).as_ref() == Some(&thread));
            if let Some((turn, id)) = known
                .filter_map(|action| Some((action.turn?, action.id)))
                .next()
            {
                self.turns.insert(thread.clone(), turn.begun_by(&id));
            }
        }
        let known = self.turns.get(&thread);
        let known = known.filter(|known| known.run == turn.run).cloned();
        Ok(Some(known.unwrap_or(turn)))
    }

    pub(crate) fn joined_turn(&mut self, action: &Action) {
        if let (Some(turn), Some(thread)) = (&action.turn, thread_of(&action.actor))
            && self.turn.as_ref().is_some_and(|now| now.first.is_none())
        {
            let turn = turn.clone().begun_by(&action.id);
            self.turns.insert(thread, turn);
        }
    }

    pub(crate) fn turn_changes(&mut self, first: &Action, ids: &[ActionId]) -> usize {
        if first.turn.is_none() || ids.len() < 2 {
            return 1;
        }
        self.actions(ids).map_or(1, |all| changes_in(&all))
    }

    pub(crate) fn turn_places(
        &mut self,
        id: &ActionId,
        newest_first: &[Action],
        titles: &HashMap<PageId, String>,
    ) -> Result<Vec<Option<EntryTurn>>, Error> {
        let changes = changes_in(newest_first);
        if changes < 2 {
            return Ok(vec![None; newest_first.len()]);
        }
        let mut places = Vec::new();
        for action in newest_first {
            places.push(self.turn_place(action, titles)?);
        }
        let all: HashSet<&Document> = places.iter().map(|place| &place.at).collect();
        let pages = all.iter().filter(|at| matches!(at, Document::Page(_)));
        let tables = all.iter().filter(|at| matches!(at, Document::Table(_)));
        let (pages, tables) = (pages.count(), tables.count());
        let told = places.into_iter().map(|place| {
            Some(EntryTurn {
                id: id.clone(),
                place,
                changes,
                pages,
                tables,
            })
        });
        Ok(told.collect())
    }

    fn turn_place(
        &mut self,
        action: &Action,
        titles: &HashMap<PageId, String>,
    ) -> Result<TurnPlace, Error> {
        let mutation = match &action.operation {
            Operation::Mutation(mutation) => Some(mutation),
            _ => None,
        };
        let (page, table) = (
            mutation.is_some_and(makes_page),
            mutation.is_some_and(makes_table),
        );
        let named = mutation.filter(|_| !page && !table);
        let named = named.and_then(|named| match (scope_of(named), named.page()) {
            (Some(Scope::Table(table)), _) => Some(Document::Table(table)),
            (_, page) => page.cloned().map(Document::Page),
        });
        let changed = || action.changes.iter().map(|(document, _)| document);
        let changed_page = changed().find_map(|document| match document {
            Document::Page(page) | Document::Comments(page) => Some(Document::Page(page.clone())),
            _ => None,
        });
        let changed_table = changed().find(|document| matches!(document, Document::Table(_)));
        let changed_table = changed_table.cloned();
        let at = named.or(match table {
            true => changed_table.or(changed_page),
            false => changed_page.or(changed_table),
        });
        let place = |at, name| TurnPlace {
            at,
            name,
            made: page || table,
        };
        Ok(match at {
            Some(Document::Page(page)) => {
                let known = titles.get(&page).cloned();
                match known.or_else(|| Some(self.any_page(&page)?.1)) {
                    Some(title) => place(Document::Page(page), title),
                    None => match self.live_row_page(&page)? {
                        Some(table) => {
                            let name = self.any_table_name(&table).unwrap_or_default();
                            place(Document::Table(table), name)
                        }
                        None => place(Document::Page(page), String::new()),
                    },
                }
            }
            Some(Document::Table(table)) => {
                let name = self.any_table_name(&table).unwrap_or_default();
                place(Document::Table(table), name)
            }
            _ => place(Document::Workspace, String::new()),
        })
    }
}
