use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT};

use crate::agent::{scope_of, sensitive_kind};
use crate::model::{self, SORT};
use crate::role::Scope;
use crate::store::Store;
use crate::workspace::Written;
use crate::workspace_commit::Turn;
use crate::{
    Action, ActionId, Actor, Applied, Capability, Changed, Created, Document, Error, Mutation,
    Operation, Origin, Permission, ProposalId, Sensitive, Workspace,
};

const PROPOSALS: &str = "proposals";
const ACTOR: &str = "actor";
const AT: &str = "at";
const DESCRIPTION: &str = "description";
const MUTATION: &str = "mutation";

pub const MAX_PROPOSALS: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub id: ProposalId,
    pub actor: Actor,
    pub at: i64,
    pub description: String,
    pub mutation: Mutation,
}

fn top(doc: &mut AutoCommit) -> Result<ObjId, Error> {
    match model::child(doc, &ROOT, PROPOSALS) {
        Some(map) => Ok(map),
        None => Ok(doc.put_object(ROOT, PROPOSALS, ObjType::Map)?),
    }
}

fn read(doc: &AutoCommit) -> Vec<Proposal> {
    let Some(map) = model::child(doc, &ROOT, PROPOSALS) else {
        return Vec::new();
    };
    model::sorted_in(doc, &map)
        .into_iter()
        .filter_map(|listed| {
            Some(Proposal {
                id: ProposalId::stored(&listed.id),
                actor: serde_json::from_str(listed.get(ACTOR)?).ok()?,
                at: listed.get(AT)?.parse().ok()?,
                description: listed.get(DESCRIPTION)?.to_owned(),
                mutation: serde_json::from_str(listed.get(MUTATION)?).ok()?,
            })
        })
        .collect()
}

fn put(doc: &mut AutoCommit, proposal: &Proposal) -> Result<(), Error> {
    let map = top(doc)?;
    let live = model::sorted_in(doc, &map);
    if live.len() >= MAX_PROPOSALS {
        return Err(Error::TooMany);
    }
    let last = live.last().map(|entry| entry.id.as_str());
    let sort = model::sort_after(&live, last)?;
    let actor = serde_json::to_string(&proposal.actor).map_err(|_| Error::WrongKind)?;
    let mutation = serde_json::to_string(&proposal.mutation).map_err(|_| Error::WrongKind)?;
    let at = proposal.at.to_string();
    model::insert_in(
        doc,
        &map,
        proposal.id.as_str(),
        &[
            (SORT, sort.as_str()),
            (ACTOR, actor.as_str()),
            (AT, at.as_str()),
            (DESCRIPTION, proposal.description.as_str()),
            (MUTATION, mutation.as_str()),
        ],
    )?;
    Ok(())
}

fn retire(doc: &mut AutoCommit, entry: &ObjId) -> Result<(), Error> {
    doc.put(entry, ACTOR, "")?;
    doc.put(entry, DESCRIPTION, "")?;
    doc.put(entry, MUTATION, "")?;
    model::mark_deleted(doc, entry)
}

fn is_id(text: &str) -> bool {
    text.len() == 32
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn collect(value: &serde_json::Value, found: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) if is_id(text) => found.push(text.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|item| collect(item, found)),
        serde_json::Value::Object(fields) => {
            fields.values().for_each(|field| collect(field, found));
        }
        _ => {}
    }
}

pub(crate) fn mentioned(mutation: &Mutation) -> Vec<String> {
    let mut found = Vec::new();
    if let Ok(value) = serde_json::to_value(mutation) {
        collect(&value, &mut found);
    }
    found
}

fn gone(error: Error, missing: &str) -> Error {
    match error {
        Error::NotFound => Error::Refused(missing.into()),
        other => other,
    }
}

fn missing(mutation: &Mutation) -> String {
    let noun = match scope_of(mutation) {
        Some(Scope::Area(_)) => "The area",
        Some(Scope::Page(_)) => "The Page",
        Some(Scope::Table(_)) => "The Table",
        Some(Scope::Source(_)) => "The Source",
        _ => "The item",
    };
    let verb = match sensitive_kind(mutation) {
        Some(Sensitive::Deletion) => "deletes",
        _ => "edits",
    };
    format!("{noun} this change {verb} no longer exists.")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

impl<S: Store> Workspace<S> {
    pub fn proposals(&mut self) -> Result<Vec<Proposal>, Error> {
        Ok(read(self.doc(&Document::Workspace)?))
    }

    fn stored_proposal(&mut self, id: &ProposalId) -> Result<Proposal, Error> {
        self.proposals()?
            .into_iter()
            .find(|kept| kept.id == *id)
            .ok_or_else(|| Error::Refused("That proposal was already approved or denied.".into()))
    }

    pub(crate) fn propose(
        &mut self,
        actor: Actor,
        origin: Origin,
        permission: Permission,
        mutation: Mutation,
    ) -> Result<Applied, Error> {
        let titles = self.page_titles()?;
        let description = self.title(
            &Operation::Mutation(mutation.clone()),
            &titles,
            &HashMap::new(),
        );
        let proposal = Proposal {
            id: ProposalId::new()?,
            actor: actor.clone(),
            at: now_ms(),
            description: description.clone(),
            mutation,
        };
        if let Err(error) = put(self.doc(&Document::Workspace)?, &proposal) {
            self.rollback();
            return Err(error);
        }
        let id = ActionId::new()?;
        let action = Action {
            id: id.clone(),
            actor,
            origin,
            permission,
            operation: Operation::Proposed {
                proposal: proposal.id.clone(),
                description,
                targets: mentioned(&proposal.mutation),
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            approver: None,
        };
        self.record(action, &[Document::Workspace], Vec::new(), Vec::new())?;
        Ok(Applied {
            action: id,
            created: Some(Created::Proposal(proposal.id)),
            changed: vec![Changed::Proposals],
            ran: Vec::new(),
        })
    }

    fn unpropose(&mut self, id: &ProposalId) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let map = model::child(doc, &ROOT, PROPOSALS).ok_or(Error::NotFound)?;
        let entry = model::live_in(doc, &map, id.as_str()).ok_or(Error::NotFound)?;
        retire(doc, &entry)?;
        Ok(Written::new(Document::Workspace, Changed::Proposals))
    }

    pub(crate) fn forget_about(&mut self, ids: &[&str]) -> Result<bool, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(doc, &ROOT, PROPOSALS) else {
            return Ok(false);
        };
        let stale: Vec<String> = model::sorted_in(doc, &map)
            .into_iter()
            .filter(|listed| {
                listed
                    .get(MUTATION)
                    .is_some_and(|json| ids.iter().any(|id| json.contains(id)))
            })
            .map(|listed| listed.id)
            .collect();
        for id in &stale {
            if let Some(entry) = model::live_in(doc, &map, id) {
                retire(doc, &entry)?;
            }
        }
        Ok(!stale.is_empty())
    }

    fn authorize(
        &mut self,
        approver: &Actor,
        by: &Permission,
        mutation: &Mutation,
    ) -> Result<(), Error> {
        self.permit(approver)?;
        if !matches!(by, Permission::Owner) {
            let scope = scope_of(mutation).ok_or(Error::NotAllowed)?;
            if !self.permission_allows(by, &scope)?.approve {
                return Err(Error::Denied {
                    capability: Capability::Approve,
                    table: self.scope_name(&scope)?,
                });
            }
        }
        Ok(())
    }

    pub fn approve(
        &mut self,
        approver: &Actor,
        by: &Permission,
        proposal: &ProposalId,
    ) -> Result<Applied, Error> {
        let stored = self.stored_proposal(proposal)?;
        let missing = missing(&stored.mutation);
        self.authorize(approver, by, &stored.mutation)
            .map_err(|error| gone(error, &missing))?;
        let prelude = self.unpropose(proposal)?;
        self.commit(Turn {
            actor: stored.actor,
            origin: Origin::Ui,
            permission: by.clone(),
            approver: Some(approver.clone()),
            mutation: stored.mutation,
            prelude,
        })
        .map_err(|error| gone(error, &missing))
    }

    pub fn deny(
        &mut self,
        approver: &Actor,
        by: &Permission,
        proposal: &ProposalId,
    ) -> Result<Applied, Error> {
        let stored = self.stored_proposal(proposal)?;
        self.authorize(approver, by, &stored.mutation)
            .map_err(|error| gone(error, &missing(&stored.mutation)))?;
        let written = self.unpropose(proposal)?;
        let id = ActionId::new()?;
        let action = Action {
            id: id.clone(),
            actor: stored.actor,
            origin: Origin::Ui,
            permission: by.clone(),
            operation: Operation::Denied {
                proposal: proposal.clone(),
                description: stored.description,
                targets: mentioned(&stored.mutation),
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            approver: Some(approver.clone()),
        };
        self.record(action, &written.touched, Vec::new(), Vec::new())?;
        Ok(Applied {
            action: id,
            created: None,
            changed: vec![Changed::Proposals],
            ran: Vec::new(),
        })
    }
}
