use std::collections::HashSet;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ROOT};
use liquid_channel::MAX_CHANGE_BYTES;
use serde::{Deserialize, Serialize};

use crate::agent::{scope_of, sensitive_kind};
use crate::clock::now_ms;
use crate::model;
use crate::references::{attachments, references};
use crate::revision::{Known, quoted};
use crate::role::Scope;
use crate::store::Store;
use crate::workspace::Written;
use crate::workspace_commit::Turn;
use crate::{
    Action, ActionId, Actor, Applied, AreaId, AttachmentId, BlockId, Capability, Changed, Created,
    Document, Error, Limit, Mutation, Operation, Origin, PageId, Permission, Place, ProposalId,
    RowId, Sensitive, Worker, Workspace,
};

pub(crate) const PROPOSALS: &str = "proposals";
const ACTOR: &str = "actor";
const AT: &str = "at";
const DESCRIPTION: &str = "description";
const MUTATION: &str = "mutation";
const RUN: &str = "run";

pub const MAX_PROPOSALS: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Staged {
    pub mutation: Mutation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<RowId>,
}

impl Staged {
    pub(crate) fn of(mutation: Mutation) -> Self {
        Self {
            mutation,
            made: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub id: ProposalId,
    pub actor: Actor,
    pub at: i64,
    pub description: String,
    pub steps: Vec<Staged>,
    pub run: Option<(BlockId, String)>,
}

pub struct FromTemplate<'a> {
    pub template: &'a PageId,
    pub title: Option<&'a str>,
    pub area: &'a AreaId,
    pub parent: Option<&'a PageId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Under {
    pub title: String,
    pub template: Option<String>,
}

impl Proposal {
    pub fn template(&self) -> Option<FromTemplate<'_>> {
        match self.steps.as_slice() {
            [
                Staged {
                    mutation:
                        Mutation::CreatePageFrom {
                            template,
                            title,
                            area,
                            parent,
                            ..
                        },
                    ..
                },
            ] => Some(FromTemplate {
                template,
                title: title.as_deref(),
                area,
                parent: parent.as_ref(),
            }),
            _ => None,
        }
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
                steps: serde_json::from_str(listed.get(MUTATION)?).ok()?,
                run: serde_json::from_str(listed.get(RUN)?).ok()?,
            })
        })
        .collect()
}

fn put(doc: &mut AutoCommit, proposal: &Proposal) -> Result<(), Error> {
    let map = model::top(doc, PROPOSALS)?;
    let held = model::sorted_in(doc, &map);
    if held.len() >= MAX_PROPOSALS {
        return Err(Error::TooMany);
    }
    let actor = serde_json::to_string(&proposal.actor).map_err(|_| Error::WrongKind)?;
    let steps = serde_json::to_string(&proposal.steps).map_err(|_| Error::WrongKind)?;
    let run = serde_json::to_string(&proposal.run).map_err(|_| Error::WrongKind)?;
    let at = proposal.at.to_string();
    model::insert_at(
        doc,
        &map,
        &held,
        Place::Last,
        proposal.id.as_str(),
        &[
            (ACTOR, actor.as_str()),
            (AT, at.as_str()),
            (DESCRIPTION, proposal.description.as_str()),
            (MUTATION, steps.as_str()),
            (RUN, run.as_str()),
        ],
    )?;
    Ok(())
}

fn retire(doc: &mut AutoCommit, entry: &ObjId) -> Result<(), Error> {
    doc.put(entry, ACTOR, "")?;
    doc.put(entry, DESCRIPTION, "")?;
    doc.put(entry, MUTATION, "")?;
    doc.put(entry, RUN, "")?;
    model::mark_deleted(doc, entry)
}

fn words(value: &serde_json::Value, found: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) => found.push(text.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|item| words(item, found)),
        serde_json::Value::Object(fields) => {
            fields.values().for_each(|field| words(field, found));
        }
        _ => {}
    }
}

fn named<T: Serialize + serde::de::DeserializeOwned>(json: &str) -> Vec<String> {
    match serde_json::from_str::<T>(json) {
        Ok(value) => references(&value),
        Err(_) => {
            let mut found = Vec::new();
            words(&serde_json::from_str(json).unwrap_or_default(), &mut found);
            found
        }
    }
}

fn targets(steps: &[Staged]) -> Vec<String> {
    steps
        .iter()
        .flat_map(|step| references(&step.mutation))
        .collect()
}

fn gone(error: Error, missing: &str) -> Error {
    match error {
        Error::NotFound => Error::Refused(missing.into()),
        other => other,
    }
}

fn missing(steps: &[Staged]) -> String {
    let first = steps.first().map(|step| &step.mutation);
    if matches!(first, Some(Mutation::MoveRows { .. })) {
        return "A row, field or Table of this move no longer exists.".into();
    }
    let noun = match first.and_then(scope_of) {
        Some(Scope::Area(_)) => "The area",
        Some(Scope::Page(_)) => "The Page",
        Some(Scope::Table(_)) => "The Table",
        Some(Scope::Source(_)) => "The Source",
        _ => "The item",
    };
    let verb = match first.and_then(sensitive_kind) {
        Some(Sensitive::Deletion) => "deletes",
        _ => "edits",
    };
    format!("{noun} this change {verb} no longer exists.")
}

fn hostless(actor: &Actor) -> bool {
    match actor {
        Actor::Agent { host, .. } => host.is_empty(),
        Actor::App { caller, .. } => hostless(caller),
        Actor::Person(_) | Actor::Automation(_) => false,
    }
}

impl<S: Store> Workspace<S> {
    pub fn proposals(&mut self) -> Result<Vec<Proposal>, Error> {
        self.proposals_for(&Permission::Owner)
    }

    pub(crate) fn proposals_for(&mut self, reader: &Permission) -> Result<Vec<Proposal>, Error> {
        let mut proposals = self.stored_proposals()?;
        for proposal in &mut proposals {
            let mut moves = false;
            let mut shown = true;
            for step in &proposal.steps {
                if let Mutation::MoveRows { from, to, .. } = &step.mutation {
                    moves = true;
                    shown &= self.shows_table(reader, from)? && self.shows_table(reader, to)?;
                }
            }
            if moves
                && shown
                && let Ok(told) =
                    self.described(Some(reader), &proposal.steps, proposal.run.as_ref())
            {
                proposal.description = told;
            }
        }
        Ok(proposals)
    }

    pub(crate) fn stored_proposals(&mut self) -> Result<Vec<Proposal>, Error> {
        Ok(read(self.doc(&Document::Workspace)?))
    }

    fn under(&mut self, page: &PageId) -> Result<Under, Error> {
        let titles = self.page_titles()?;
        let template = self.template_of(page)?;
        Ok(Under {
            title: match titles.get(page) {
                Some(title) => title.clone(),
                None => self.row_page_title(page)?.unwrap_or_default(),
            },
            template: template.map(|template| titles.get(&template).cloned().unwrap_or_default()),
        })
    }

    pub fn proposed_under(&mut self, proposal: &Proposal) -> Result<Option<Under>, Error> {
        let Some(parent) = proposal.template().and_then(|from| from.parent) else {
            return Ok(None);
        };
        match self.under(parent) {
            Ok(under) => Ok(Some(under)),
            Err(Error::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn deny_hostless_proposals(&mut self) -> Result<(), Error> {
        let owner = Actor::Person(self.owner().clone());
        for proposal in self.stored_proposals()? {
            if hostless(&proposal.actor) {
                self.deny_stored(&owner, &Permission::Owner, proposal)?;
            }
        }
        Ok(())
    }

    fn stored_proposal(&mut self, id: &ProposalId) -> Result<Proposal, Error> {
        self.stored_proposals()?
            .into_iter()
            .find(|kept| kept.id == *id)
            .ok_or_else(|| Error::Refused("That proposal was already approved or denied.".into()))
    }

    pub fn proposed_workers(
        &mut self,
        proposal: &ProposalId,
    ) -> Result<Vec<(RowId, Worker)>, Error> {
        let mut workers = Vec::new();
        for step in self.stored_proposal(proposal)?.steps {
            if let Mutation::MoveRows { from, rows, .. } = &step.mutation {
                workers.extend(self.row_workers(from, rows)?);
            }
        }
        Ok(workers)
    }

    pub(crate) fn propose(
        &mut self,
        actor: Actor,
        origin: Origin,
        permission: Permission,
        mutation: Mutation,
    ) -> Result<Applied, Error> {
        if let Mutation::ImportMarkdown { files, .. } = &mutation
            && files.iter().map(|file| file.text.len()).sum::<usize>() > MAX_CHANGE_BYTES
        {
            return Err(Error::Limit(Limit {
                name: "MAX_CHANGE_BYTES",
                value: MAX_CHANGE_BYTES,
            }));
        }
        self.propose_staged(actor, origin, permission, vec![Staged::of(mutation)], None)
    }

    fn described(
        &mut self,
        reader: Option<&Permission>,
        steps: &[Staged],
        run: Option<&(BlockId, String)>,
    ) -> Result<String, Error> {
        let titles = self.page_titles()?;
        let summary: Vec<String> = steps
            .iter()
            .map(|step| {
                self.title(
                    reader,
                    &Operation::Mutation(step.mutation.clone()),
                    &titles,
                    &mut Known::default(),
                )
            })
            .collect();
        let mut summary = summary.join("; ");
        for step in steps {
            if let Mutation::CreateAutomation { setup } | Mutation::SetAutomation { setup, .. } =
                &step.mutation
                && let Some(assign) = setup.assigns()
            {
                let when = self.assign_condition(setup)?;
                summary = format!("{summary}; it {}{when}", self.assign_summary(assign)?);
            }
            if let Mutation::CreatePageFrom {
                template,
                parent: Some(page),
                ..
            }
            | Mutation::InsertTemplate { template, page, .. } = &step.mutation
                && let Some(joined) = self.under(page)?.template
            {
                summary = format!(
                    "{summary}; it becomes part of the template {}{}",
                    quoted(&joined),
                    self.template_summary(template)?
                );
            } else if let Mutation::CreatePageFrom { template, .. }
            | Mutation::InsertTemplate { template, .. } = &step.mutation
            {
                summary = format!("{summary}{}", self.template_summary(template)?);
            }
            if let Mutation::MoveRows {
                from, to, fields, ..
            } = &step.mutation
            {
                summary.push_str(&self.matching_summary(from, to, fields)?);
            }
        }
        Ok(match run {
            Some((app, action)) => {
                let name = self
                    .apps()?
                    .into_iter()
                    .find(|entry| entry.id == *app)
                    .map_or_else(String::new, |entry| entry.name);
                format!("Run {action} of {name}: {summary}")
            }
            None => summary,
        })
    }

    pub(crate) fn propose_staged(
        &mut self,
        actor: Actor,
        origin: Origin,
        permission: Permission,
        steps: Vec<Staged>,
        run: Option<(BlockId, String)>,
    ) -> Result<Applied, Error> {
        if steps.iter().any(|step| {
            matches!(
                step.mutation,
                Mutation::ApplyAppDraft { .. } | Mutation::RestoreAppVersion { .. }
            )
        }) {
            return Err(Error::NotAllowed);
        }
        let description = self.described(None, &steps, run.as_ref())?;
        let proposal = Proposal {
            id: ProposalId::new()?,
            actor: actor.clone(),
            at: now_ms(),
            description: description.clone(),
            steps,
            run,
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
                targets: targets(&proposal.steps),
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            approver: None,
            quiet: false,
        };
        self.record(action, &[Document::Workspace], Vec::new(), Vec::new())?;
        Ok(Applied {
            action: id,
            created: Some(Created::Proposal(proposal.id)),
            changed: vec![Changed::Proposals],
            ran: Vec::new(),
            left: crate::Left::default(),
        })
    }

    fn unpropose(&mut self, id: &ProposalId) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let map = model::child(doc, &ROOT, PROPOSALS).ok_or(Error::NotFound)?;
        let entry = model::live_in(doc, &map, id.as_str()).ok_or(Error::NotFound)?;
        retire(doc, &entry)?;
        Ok(Written::new(Document::Workspace, Changed::Proposals))
    }

    pub(crate) fn forget_about(
        &mut self,
        ids: &[&str],
    ) -> Result<Option<Vec<AttachmentId>>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let Some(map) = model::child(doc, &ROOT, PROPOSALS) else {
            return Ok(None);
        };
        let mut files = Vec::new();
        let stale: Vec<String> = model::sorted_in(doc, &map)
            .into_iter()
            .filter(|listed| {
                let steps = named::<Vec<Staged>>(listed.get(MUTATION).unwrap_or_default());
                let run = named::<Option<(BlockId, String)>>(listed.get(RUN).unwrap_or_default());
                (steps.iter().chain(&run)).any(|named| ids.contains(&named.as_str()))
            })
            .map(|listed| {
                let steps = listed.get(MUTATION).unwrap_or_default();
                if let Ok(steps) = serde_json::from_str::<Vec<Staged>>(steps) {
                    files.extend(attachments(&steps));
                }
                listed.id
            })
            .collect();
        for id in &stale {
            if let Some(entry) = model::live_in(doc, &map, id) {
                retire(doc, &entry)?;
            }
        }
        Ok((!stale.is_empty()).then_some(files))
    }

    fn authorize(
        &mut self,
        approver: &Actor,
        by: &Permission,
        mutation: &Mutation,
    ) -> Result<(), Error> {
        self.permit(approver)?;
        if matches!(by, Permission::Owner) {
            return Ok(());
        }
        let mut scopes = vec![self.scope_of(mutation)?.ok_or(Error::NotAllowed)?];
        if let Mutation::MoveRows { to, .. } = mutation {
            scopes.push(Scope::Table(to.clone()));
        }
        for scope in scopes {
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
        let missing = missing(&stored.steps);
        for step in &stored.steps {
            self.authorize(approver, by, &step.mutation)
                .and_then(|()| self.check_still_named(&stored.actor, &step.mutation))
                .map_err(|error| gone(error, &missing))?;
        }
        let prelude = self.unpropose(proposal)?;
        if let Some(run) = stored.run {
            return self
                .approve_run(stored.actor, approver, by, &run, &stored.steps, prelude)
                .map_err(|error| gone(error, &missing));
        }
        let mutation = stored
            .steps
            .into_iter()
            .next()
            .ok_or(Error::NotFound)?
            .mutation;
        self.commit(Turn {
            actor: stored.actor,
            origin: Origin::Ui,
            permission: by.clone(),
            approver: Some(approver.clone()),
            mutation,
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
        self.deny_stored(approver, by, stored)
    }

    fn deny_stored(
        &mut self,
        approver: &Actor,
        by: &Permission,
        stored: Proposal,
    ) -> Result<Applied, Error> {
        for step in &stored.steps {
            self.authorize(approver, by, &step.mutation)
                .map_err(|error| gone(error, &missing(&stored.steps)))?;
        }
        let files = attachments(&stored.steps).into_iter().collect();
        let forgotten = self
            .forgotten(files, &HashSet::new(), Some(&stored.id))
            .unwrap_or_default();
        let written = self.unpropose(&stored.id)?;
        let id = ActionId::new()?;
        let action = Action {
            id: id.clone(),
            actor: stored.actor,
            origin: Origin::Ui,
            permission: by.clone(),
            operation: Operation::Denied {
                proposal: stored.id,
                description: stored.description,
                targets: targets(&stored.steps),
            },
            changes: Vec::new(),
            heads: Vec::new(),
            at: 0,
            approver: Some(approver.clone()),
            quiet: false,
        };
        self.pending.extend(forgotten);
        self.record(action, &written.touched, Vec::new(), Vec::new())?;
        Ok(Applied {
            action: id,
            created: None,
            changed: vec![Changed::Proposals],
            ran: Vec::new(),
            left: crate::Left::default(),
        })
    }
}
