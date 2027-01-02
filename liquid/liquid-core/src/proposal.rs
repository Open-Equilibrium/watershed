use std::collections::{HashMap, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ROOT, ReadDoc};
use liquid_channel::MAX_CHANGE_BYTES;
use serde::{Deserialize, Serialize};

use crate::agent::{scope_of, sensitive_kind};
use crate::agent_grant;
use crate::clock::now_ms;
use crate::history::Header;
use crate::references::{attachments, references};
use crate::revision::Known;
use crate::role::Scope;
use crate::store::Store;
use crate::told_name::{ToldName, quoted};
use crate::workspace::Written;
use crate::workspace_commit::Turn;
use crate::{
    Action, ActionId, Actor, AgentTurn, Applied, AreaId, AttachmentId, BlockId, Capability,
    Changed, Created, Document, Error, FieldId, Limit, Mutation, Operation, Origin, PageId,
    Permission, Place, ProposalId, RowId, Sensitive, Worker, Workspace,
};
use crate::{database, model};

const CHANGED_SINCE: &str =
    "This change no longer matches the Proposal. Deny it and let the agent propose it again.";
pub(crate) const PROPOSALS: &str = "proposals";
const ACTOR: &str = "actor";
const AT: &str = "at";
const DESCRIPTION: &str = "description";
const MUTATION: &str = "mutation";
const RUN: &str = "run";
const TURN: &str = "turn";
const ASKED_BY: &str = "asked_by";
const ENDED: &str = "ended";
const WAITING: &str = "waiting";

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

#[derive(Clone, Copy)]
enum Ended {
    Allowed,
    Denied,
    Withdrawn,
}

impl Ended {
    fn name(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Denied => "denied",
            Self::Withdrawn => "withdrawn",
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
    pub turn: Option<AgentTurn>,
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

fn proposed_at(doc: &AutoCommit, id: &ProposalId) -> Option<ActionId> {
    let entry = model::live(doc, PROPOSALS, id.as_str())?;
    let change = doc.get_change_by_hash(&doc.hash_for_opid(&entry)?)?;
    Some(
        serde_json::from_str::<Header>(change.message()?)
            .ok()?
            .action,
    )
}

#[derive(Eq, Hash, PartialEq)]
enum Input<'a> {
    Row,
    Cell(&'a FieldId),
    Values(&'a FieldId),
}

type Replaced<'a> = HashMap<Document, HashMap<&'a RowId, HashSet<Input<'a>>>>;

fn replaced<'a>(steps: &'a [Staged]) -> Replaced<'a> {
    let made: HashSet<_> = steps.iter().filter_map(|step| step.made.as_ref()).collect();
    let mut found = Replaced::new();
    let mut note = |table: &BlockId, row: &'a RowId, field: Input<'a>| {
        if made.contains(row) {
            return;
        }
        let rows = found.entry(Document::Table(table.clone())).or_default();
        rows.entry(row).or_default().insert(field);
    };
    for step in steps {
        match &step.mutation {
            Mutation::ChangeTables { tables } | Mutation::ImportTables { tables, .. } => {
                for change in tables {
                    for row in change.rows.iter().filter(|row| !row.added) {
                        for (field, _) in &row.cells {
                            note(&change.table, &row.row, Input::Cell(field));
                        }
                    }
                    for row in &change.removed {
                        note(&change.table, row, Input::Row);
                    }
                }
            }
            Mutation::MoveRows {
                from, rows, fields, ..
            } => {
                for (field, how) in fields {
                    if *how == crate::FieldMove::LeaveOut {
                        for row in rows {
                            note(from, row, Input::Cell(field));
                        }
                    }
                }
            }
            Mutation::RemoveRow { block, row } => note(block, row, Input::Row),
            Mutation::RemoveRows { block, rows } => {
                for row in rows {
                    note(block, row, Input::Row);
                }
            }
            mutation => mutation.edited_cells(|table, row, field, from| {
                let input = if from.is_some() {
                    Input::Values(field)
                } else {
                    Input::Cell(field)
                };
                note(table, row, input);
            }),
        }
    }
    found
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
                turn: (listed.get(TURN)).and_then(|turn| serde_json::from_str(turn).ok()),
            })
        })
        .collect()
}

fn put(doc: &mut AutoCommit, proposal: &Proposal) -> Result<(), Error> {
    let map = model::top(doc, PROPOSALS)?;
    let held = model::Siblings::read(doc, &map, |_| true);
    if held.living.len() >= MAX_PROPOSALS {
        return Err(Error::TooMany);
    }
    let actor = serde_json::to_string(&proposal.actor).map_err(|_| Error::WrongKind)?;
    let steps = serde_json::to_string(&proposal.steps).map_err(|_| Error::WrongKind)?;
    let run = serde_json::to_string(&proposal.run).map_err(|_| Error::WrongKind)?;
    let turn = proposal.turn.as_ref().map(serde_json::to_string);
    let turn = turn.transpose().map_err(|_| Error::WrongKind)?;
    let at = proposal.at.to_string();
    let mut values = vec![
        (ACTOR, actor.as_str()),
        (AT, at.as_str()),
        (DESCRIPTION, proposal.description.as_str()),
        (MUTATION, steps.as_str()),
        (RUN, run.as_str()),
    ];
    values.extend(turn.as_deref().map(|turn| (TURN, turn)));
    model::insert_at(doc, &map, &held, Place::Last, proposal.id.as_str(), &values)?;
    Ok(())
}

fn asked_by(actor: &str) -> Option<String> {
    match serde_json::from_str(actor).ok()? {
        Actor::Agent { host, thread, .. } => Some(agent_grant::key(&host, &thread)),
        _ => None,
    }
}

fn retire(doc: &mut AutoCommit, entry: &ObjId, ended: Ended) -> Result<(), Error> {
    let actor = model::string(doc, entry, ACTOR);
    if let Some(thread) = actor.as_deref().and_then(asked_by) {
        doc.put(entry, ASKED_BY, thread)?;
        doc.put(entry, ENDED, ended.name())?;
    }
    doc.put(entry, ACTOR, "")?;
    doc.put(entry, DESCRIPTION, "")?;
    doc.put(entry, MUTATION, "")?;
    doc.put(entry, RUN, "")?;
    if model::string(doc, entry, TURN).is_some() {
        doc.put(entry, TURN, "")?;
    }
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
        if !proposals.is_empty() {
            let titles = self.page_titles()?;
            let known = &mut Known::default();
            for proposal in &mut proposals {
                proposal.description =
                    self.names_told(reader, &proposal.description, &titles, known);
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

    pub(crate) fn stored_proposal(&mut self, id: &ProposalId) -> Result<Proposal, Error> {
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
        let bytes = match &mutation {
            Mutation::ImportMarkdown { files, .. } => {
                files.iter().map(|file| file.text.len()).sum()
            }
            Mutation::ImportTables { tables, .. } => {
                serde_json::to_vec(tables).map_or(usize::MAX, |tables| tables.len())
            }
            _ => 0,
        };
        if bytes > MAX_CHANGE_BYTES {
            return Err(Error::Limit(Limit {
                name: "MAX_CHANGE_BYTES",
                value: MAX_CHANGE_BYTES,
            }));
        }
        self.propose_staged(actor, origin, permission, vec![Staged::of(mutation)], None)
    }

    fn described(
        &mut self,
        steps: &[Staged],
        run: Option<&(BlockId, String)>,
    ) -> Result<String, Error> {
        let mut summary = Vec::new();
        for step in steps {
            let operation = Operation::Mutation(step.mutation.clone());
            let mut title = self.nameless_title(&operation, &mut Known::default());
            if let Mutation::SetAppDraftCheck { block, .. } = &step.mutation {
                let draft = self.app_draft(block)?.ok_or(Error::DraftChanged)?;
                title.push_str(&format!(" (version {})", draft.content));
            }
            if step.mutation.sets_automation() {
                title.push_str(&self.automation_later(&step.mutation)?);
            }
            summary.push(title);
            for table in self.tables_taken(&step.mutation)? {
                summary.push(format!(
                    "Deleted the Table {}",
                    ToldName::Table(table).later()
                ));
            }
        }
        let mut summary = summary.join("; ");
        for step in steps {
            match &step.mutation {
                Mutation::CreatePageFrom {
                    template, parent, ..
                } => {
                    summary.push_str(&self.made_from(template, parent.as_ref())?);
                }
                Mutation::InsertTemplate { template, page, .. } => {
                    summary.push_str(&self.made_from(template, Some(page))?);
                }
                Mutation::MoveRows {
                    from, to, fields, ..
                } => summary.push_str(&self.matching_summary(from, to, fields)?),
                _ => {}
            }
        }
        Ok(match run {
            Some((app, action)) => {
                let app = ToldName::App(app.clone()).later();
                format!("Run {} of {app}: {summary}", quoted(action))
            }
            None => summary,
        })
    }

    fn made_from(&mut self, template: &PageId, within: Option<&PageId>) -> Result<String, Error> {
        let joined = match within {
            Some(page) => self.template_of(page)?,
            None => None,
        };
        let joined = joined.map(|joined| {
            let joined = ToldName::Page(joined).later();
            format!("; it becomes part of the template {joined}")
        });
        let made = ToldName::MadeFrom(template.clone()).later();
        Ok(joined.unwrap_or_default() + &made)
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
        let description = self.described(&steps, run.as_ref())?;
        let id = ActionId::new()?;
        let turn = self.turn_for(&actor)?;
        let proposal = Proposal {
            id: ProposalId::new()?,
            actor: actor.clone(),
            at: now_ms(),
            description: description.clone(),
            steps,
            run,
            turn: turn.map(|turn| turn.begun_by(&id)),
        };
        if let Err(error) = put(self.doc(&Document::Workspace)?, &proposal) {
            self.rollback();
            return Err(error);
        }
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
            began: None,
            approver: None,
            quiet: false,
            turn: None,
        };
        let mut changed = vec![Changed::Proposals];
        let touched = [Document::Workspace];
        self.record(action, &touched, Vec::new(), Vec::new(), &mut changed)?;
        Ok(Applied {
            created: Some(Created::Proposal(proposal.id)),
            ..Applied::new(id, changed)
        })
    }

    pub(crate) fn proposal_state(
        &mut self,
        host: &str,
        thread: &str,
        id: &str,
    ) -> Result<String, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let kept = model::child(doc, &ROOT, PROPOSALS)
            .and_then(|map| model::stored_in(doc, &map, id))
            .ok_or(Error::NotFound)?;
        let text = |key| kept.get(key).unwrap_or_default();
        let (by, state) = match kept.is_live() {
            true => (asked_by(text(ACTOR)), WAITING),
            false => (Some(text(ASKED_BY).to_owned()), text(ENDED)),
        };
        if by != Some(agent_grant::key(host, thread)) {
            return Err(Error::NotFound);
        }
        Ok(state.to_owned())
    }

    fn unpropose(&mut self, id: &ProposalId, ended: Ended) -> Result<Written, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let map = model::child(doc, &ROOT, PROPOSALS).ok_or(Error::NotFound)?;
        let entry = model::live_in(doc, &map, id.as_str()).ok_or(Error::NotFound)?;
        retire(doc, &entry, ended)?;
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
                retire(doc, &entry, Ended::Withdrawn)?;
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
        let scopes = self.scopes_of(mutation)?;
        if scopes.is_empty() {
            return Err(Error::NotAllowed);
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

    fn check_replaced(&mut self, proposal: &Proposal, by: &Permission) -> Result<(), Error> {
        let rows = replaced(&proposal.steps);
        if rows.is_empty() {
            return Ok(());
        }
        let stale = || Error::Refused(CHANGED_SINCE.into());
        let id = proposed_at(self.doc(&Document::Workspace)?, &proposal.id).ok_or_else(stale)?;
        let asked = self.store.action(&id)?.ok_or_else(stale)?;
        let documents: Vec<_> = rows.keys().cloned().collect();
        let past = self.heads_at(&documents, &asked)?;
        if past.len() != documents.len() {
            return Err(stale());
        }
        for (document, heads) in past {
            let Document::Table(table) = &document else {
                continue;
            };
            let readable = self.shows_table(by, table)?;
            let doc = self.doc(&document)?;
            if doc.get_heads() == heads {
                continue;
            }
            let then = model::earlier(doc, &heads)?;
            let old = database::row_values(&then, table)?;
            let current = database::row_values(doc, table)?;
            for (row, fields) in &rows[&document] {
                let (before, now) = (old.get(row), current.get(row));
                for input in fields {
                    let (Input::Cell(id) | Input::Values(id)) = input else {
                        if before != now {
                            return Err(stale());
                        }
                        continue;
                    };
                    let key = id.as_str();
                    let changed = match (old.fields.get(key), current.fields.get(key)) {
                        (Some(_), None) if readable => {
                            let name = quoted(&database::live(&then, table)?.field(id)?.name);
                            return Err(Error::Refused(format!(
                                "The field {name} was removed. {CHANGED_SINCE}"
                            )));
                        }
                        (Some(_), None) => true,
                        (Some(was), Some(field))
                            if matches!(input, Input::Values(_)) && was.several =>
                        {
                            !field.several
                        }
                        _ => before.get(key) != now.get(key),
                    };
                    if changed {
                        return Err(stale());
                    }
                }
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
        self.approve_told(approver, by, proposal, None)
    }

    pub fn approve_told(
        &mut self,
        approver: &Actor,
        by: &Permission,
        proposal: &ProposalId,
        told: Option<&str>,
    ) -> Result<Applied, Error> {
        let stored = self.stored_proposal(proposal)?;
        if hostless(&stored.actor) {
            return Err(Error::Refused(
                "This proposal names no agent host, so it can only be denied.".into(),
            ));
        }
        let (proposer, check_reads) = if let Some((first, rest)) = stored.steps.split_first()
            && let Some(merge) = first.mutation.merging()
        {
            let proposer = self.authority(&stored.actor)?;
            self.gate(&proposer, &first.mutation)
                .map_err(|_| crate::row_merge::unreachable())?;
            let (_, now) = self.merge_settings(&proposer, merge)?;
            if now != rest {
                return Err(Error::Refused(CHANGED_SINCE.into()));
            }
            (proposer, false)
        } else {
            (
                self.proposer_rights(&stored.actor)?,
                matches!(stored.actor, Actor::Agent { .. }),
            )
        };
        let missing = missing(&stored.steps);
        let mut check_description = false;
        for step in &stored.steps {
            self.authorize(approver, by, &step.mutation)
                .map_err(|error| gone(error, &missing))?;
            if check_reads {
                self.check_reads(&proposer, &step.mutation, true)
                    .map_err(|error| match error {
                        Error::Denied {
                            capability: Capability::Read,
                            ..
                        } => Error::Refused(
                            "This change uses something its agent may no longer read. \
                             Deny it and make the change yourself."
                                .into(),
                        ),
                        other => gone(other, &missing),
                    })?;
            }
            if matches!(
                step.mutation,
                Mutation::DeletePage { .. }
                    | Mutation::DeleteTable { .. }
                    | Mutation::RemoveRow { .. }
                    | Mutation::RemoveRows { .. }
                    | Mutation::RemoveView { .. }
                    | Mutation::RemoveViews { .. }
                    | Mutation::ChangeTables { .. }
                    | Mutation::ImportTables { .. }
            ) {
                check_description = true;
                let tables = self
                    .tables_taken(&step.mutation)
                    .map_err(|error| gone(error, &missing))?;
                for table in tables {
                    self.scope_gate(&proposer, &Scope::Table(table))?;
                }
            }
            if matches!(step.mutation, Mutation::SetAppDraftCheck { .. }) {
                check_description = true;
            }
            if step.mutation.sets_automation() {
                check_description = true;
                if self
                    .automation_told(by, &step.mutation, None, false)?
                    .is_none()
                {
                    return Err(Error::Refused(CHANGED_SINCE.into()));
                }
            }
        }
        if check_description
            && self
                .described(&stored.steps, stored.run.as_ref())
                .map_err(|error| gone(error, &missing))?
                != stored.description
        {
            return Err(Error::Refused(CHANGED_SINCE.into()));
        }
        if let Some(loss) = self.proposed_loss(&stored)?
            && told != Some(loss.mark.as_str())
        {
            return Err(Error::Loses);
        }
        self.check_replaced(&stored, by)
            .map_err(|error| gone(error, &missing))?;
        let turn = std::mem::replace(&mut self.turn, stored.turn.clone());
        let approved = self.approve_stored(approver, by, stored);
        self.turn = turn;
        approved.map_err(|error| gone(error, &missing))
    }

    fn approve_stored(
        &mut self,
        approver: &Actor,
        by: &Permission,
        stored: Proposal,
    ) -> Result<Applied, Error> {
        let mut prelude = self.unpropose(&stored.id, Ended::Allowed)?;
        if let Some(run) = stored.run {
            return self.approve_run(stored.actor, approver, by, &run, &stored.steps, prelude);
        }
        let mut steps = stored.steps.into_iter();
        let step = steps.next().ok_or(Error::NotFound)?;
        if step.mutation.merging().is_some() {
            prelude.absorb(self.write_merge_settings(steps.as_slice(), false)?);
        }
        let mut applied = self.commit(Turn {
            actor: stored.actor,
            origin: Origin::Ui,
            permission: by.clone(),
            approver: Some(approver.clone()),
            mutation: step.mutation,
            prelude,
        })?;
        for step in steps {
            if let Mutation::SetAutomation { setup, .. } = step.mutation
                && setup.asks_first()
            {
                applied.left.notices.push(setup.stays_off());
            }
        }
        Ok(applied)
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
            .forgotten(files, None, Some(&stored.id))
            .unwrap_or_default();
        let id = ActionId::new()?;
        let written = self.unpropose(&stored.id, Ended::Denied)?;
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
            began: None,
            approver: Some(approver.clone()),
            quiet: false,
            turn: None,
        };
        self.pending.extend(forgotten);
        let mut changed = vec![Changed::Proposals];
        let touched = &written.touched;
        self.record(action, touched, Vec::new(), Vec::new(), &mut changed)?;
        Ok(Applied::new(id, changed))
    }
}
