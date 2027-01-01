use std::fmt::Display;

use liquid_channel::{Failure, HISTORY_DEFAULT, HISTORY_MAX};
use serde_json::{Value, json};

use crate::agent::OTHER_AGENTS;
use crate::agent_grant::{self, GrantState};
use crate::agent_link::{no_access, still_starting};
use crate::role::Scope;
use crate::store::Store;
use crate::workspace::Written;
use crate::workspace_commit::Turn;
use crate::{
    Actor, AgentProfileId, Applied, AreaId, Changed, Created, EntryQuery, Error, Mutation, Origin,
    PageId, Permission, Request, Workspace,
};

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        match error {
            Error::NoGrant => no_grant(),
            Error::NotAllowed => Failure::new("not_allowed", "Liquid does not allow that."),
            Error::NotFound => {
                Failure::new("not_found", "Liquid found nothing with that id or name.")
            }
            Error::Denied { capability, table } => Failure::new(
                "denied",
                if table.is_empty() {
                    format!("The agent's Role does not allow {capability} on that item.")
                } else {
                    format!("The agent's Role does not allow {capability} on {table}.")
                },
            ),
            Error::Refused(message) => Failure::new("refused", message),
            Error::App(message) => Failure::new("app", message),
            Error::NoChange => Failure::new("no_change", "Nothing would change."),
            Error::NoCheck => Failure::new("no_check", "Check this draft first."),
            Error::Conflict | Error::Changed | Error::DraftChanged => {
                Failure::new("conflict", "A later change got there first.")
            }
            Error::Passage(error) => Failure::new(error.code(), error.to_string()),
            Error::Loses => Failure::new("refused", "Allowing this would lose values."),
            Error::MovedSince(since) => Failure::new(
                "conflict",
                format!("The row in {} was changed or moved since.", since.table),
            ),
            Error::Limit(limit) => Failure::limit(
                "limit",
                format!("{} is reached: it allows {}.", limit.name, limit.value),
                limit.value,
                None,
            ),
            Error::TooMany | Error::TooLong | Error::TooLarge => {
                Failure::new("limit", "Liquid refused it: a limit is reached.")
            }
            other => Failure::new(
                "failed",
                format!("Liquid could not apply the change: {other:?}"),
            ),
        }
    }
}

fn no_grant() -> Failure {
    Failure::new("no_grant", "Allow this thread in Liquid's Chat first.")
}

fn origin_name(origin: &Origin) -> &'static str {
    match origin {
        Origin::Ui => "app",
        Origin::Api => "api",
        Origin::Automation => "automation",
        Origin::Cli => "cli",
    }
}

pub(crate) type Answer = Result<Value, Failure>;

pub(crate) struct Call<'a> {
    pub(crate) actor: &'a Actor,
    pub(crate) permission: &'a Permission,
    pub(crate) args: &'a Value,
    pub(crate) changed: &'a mut Vec<Changed>,
}

impl<'a> Call<'a> {
    fn given<T>(
        &self,
        key: &str,
        kind: &str,
        read: impl FnOnce(&'a Value) -> Option<T>,
    ) -> Result<Option<T>, Failure> {
        match self.args.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => read(value)
                .map(Some)
                .ok_or_else(|| usage(format!("{key} takes {kind}."))),
        }
    }

    pub(crate) fn text(&self, key: &str) -> Result<Option<&'a str>, Failure> {
        self.given(key, "text", Value::as_str)
    }

    pub(crate) fn required(&self, key: &str) -> Result<&'a str, Failure> {
        self.text(key)?
            .ok_or_else(|| usage(format!("The argument {key} is missing.")))
    }

    pub(crate) fn is_set(&self, key: &str) -> Result<bool, Failure> {
        let set = self.given(key, "true or false", Value::as_bool)?;
        Ok(set.unwrap_or_default())
    }

    pub(crate) fn strings(&self, key: &str) -> Result<Vec<&'a str>, Failure> {
        let items = match self.args.get(key) {
            None | Some(Value::Null) => return Ok(Vec::new()),
            Some(Value::Array(items)) => items.iter(),
            Some(_) => return Err(usage(format!("{key} takes a list of text"))),
        };
        items
            .map(|item| {
                item.as_str()
                    .ok_or_else(|| usage(format!("{key} takes text")))
            })
            .collect()
    }

    pub(crate) fn limit(
        &self,
        command: &str,
        holds: String,
        most: usize,
        default: usize,
    ) -> Result<usize, Failure> {
        let given = self.given("limit", "a whole number", Value::as_u64)?;
        let limit = given.map_or(default, |limit| {
            usize::try_from(limit).unwrap_or(usize::MAX)
        });
        if limit > most {
            return Err(Failure::limit("limit", holds, most, Some(command)));
        }
        Ok(limit)
    }

    pub(crate) fn window(
        &self,
        command: &str,
        holds: String,
        most: usize,
        default: usize,
    ) -> Result<Window, Failure> {
        let limit = self.limit(command, holds, most, default)?;
        if limit == 0 {
            return Err(usage(format!("{command} --limit takes at least 1.")));
        }
        let start = self.text("cursor")?.map_or(Ok(0), |cursor| {
            cursor
                .parse::<usize>()
                .map_err(|_| usage(format!("The cursor is not one from {command}.")))
        })?;
        Ok(Window { start, limit })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Window {
    pub(crate) start: usize,
    pub(crate) limit: usize,
}

impl Window {
    pub(crate) fn end(self) -> usize {
        self.start.saturating_add(self.limit)
    }

    pub(crate) fn mark(self, answer: &mut Value, more: bool) {
        if more {
            answer["cursor"] = json!(self.end().to_string());
        }
    }
}

pub(crate) fn sorting(spec: &str) -> Result<(&str, bool), Failure> {
    match spec.rsplit_once(':') {
        None => Ok((spec, false)),
        Some((name, "asc" | "")) => Ok((name, false)),
        Some((name, "desc")) => Ok((name, true)),
        Some((_, order)) => Err(usage(format!(
            "{order} is no sort direction. Use asc or desc."
        ))),
    }
}

pub(crate) fn usage(message: impl Into<String>) -> Failure {
    Failure::new("usage", message)
}

pub(crate) fn missing(noun: &str) -> Failure {
    Failure::new("not_found", format!("No such {noun}."))
}

pub(crate) fn pick<T: Display>(
    given: &str,
    noun: &str,
    found: Vec<(T, impl AsRef<str>)>,
) -> Result<T, Failure> {
    let by_id = found.iter().position(|(id, _)| id.to_string() == given);
    let named: Vec<usize> = (0..found.len())
        .filter(|&at| found[at].1.as_ref() == given)
        .collect();
    let at = match (by_id, named.as_slice()) {
        (Some(at), _) => at,
        (None, [only]) => *only,
        (None, []) => {
            return Err(Failure::new(
                "not_found",
                format!("No {noun} with the id or name {given}."),
            ));
        }
        (None, many) => {
            let ids: Vec<String> = many.iter().map(|&at| found[at].0.to_string()).collect();
            return Err(Failure::new(
                "ambiguous",
                format!("More than one {noun} is named {given}: {}.", ids.join(", ")),
            ));
        }
    };
    found
        .into_iter()
        .nth(at)
        .map(|(id, _)| id)
        .ok_or_else(|| missing(noun))
}

pub(crate) fn answer(applied: &Applied) -> Value {
    match &applied.created {
        Some(Created::Proposal(proposal)) => json!({"proposal": proposal.to_string()}),
        _ => json!({"action": applied.action.to_string()}),
    }
}

impl<S: Store> Workspace<S> {
    fn agent_on(&self, host: &str, thread: &str, profile: Option<&AgentProfileId>) -> Actor {
        Actor::Agent {
            profile: profile
                .cloned()
                .unwrap_or_else(|| AgentProfileId::new(OTHER_AGENTS)),
            for_person: self.owner().clone(),
            host: host.to_owned(),
            host_name: String::new(),
            thread: thread.to_owned(),
        }
    }

    pub fn known_agent(
        &mut self,
        host: &str,
        thread: &str,
        profile: Option<&AgentProfileId>,
    ) -> Result<Actor, Failure> {
        let actor = self.agent_on(host, thread, profile);
        let live = self.live_agent_grant(&agent_grant::key(host, thread))?;
        if live.is_some_and(|grant| grant.link.is_some()) {
            return Err(no_access());
        }
        match self.authority(&actor) {
            Ok(_) => Ok(actor),
            Err(Error::NoGrant) if self.starting(host, thread)? => Err(still_starting()),
            Err(error) => Err(error.into()),
        }
    }

    pub fn agent_actor(
        &mut self,
        host: &str,
        thread: &str,
        profile: Option<&AgentProfileId>,
        changed: &mut Vec<Changed>,
    ) -> Result<Actor, Failure> {
        let known = self.known_agent(host, thread, profile);
        if matches!(&known, Err(failure) if failure.code == no_grant().code) {
            let actor = self.agent_on(host, thread, profile);
            if self.request_agent_grant(&actor)? {
                changed.push(Changed::Workspace);
            }
        }
        known
    }

    fn request_agent_grant(&mut self, actor: &Actor) -> Result<bool, Failure> {
        let Actor::Agent {
            profile,
            host,
            thread,
            ..
        } = actor
        else {
            return Ok(false);
        };
        let known = self.agent_grant(&agent_grant::key(host, thread))?;
        match known.map(|grant| grant.state) {
            Some(GrantState::Requested) => return Ok(false),
            Some(GrantState::Denied) => {
                return Err(Failure::new("denied", "The person denied this thread."));
            }
            _ => {}
        }
        let permission = Permission::Role(self.agent_role(profile)?);
        let mutation = Mutation::RequestAgentGrant {
            host: host.clone(),
            thread: thread.clone(),
            profile: profile.clone(),
        };
        self.commit(Turn {
            actor: actor.clone(),
            origin: Origin::Cli,
            permission,
            approver: None,
            mutation,
            prelude: Written::default(),
        })?;
        Ok(true)
    }

    pub fn cli(
        &mut self,
        actor: Actor,
        command: &str,
        args: Value,
    ) -> Result<(Value, Vec<Changed>), Failure> {
        let mut changed = Vec::new();
        let answer = self
            .on_one_day(|w| {
                let reader = w.authority(&actor)?;
                w.reading_as(&reader, |w| {
                    w.dispatch(&reader, actor, command, args, &mut changed)
                })
            })
            .map_err(|mut failure| {
                if failure.code == "limit" {
                    failure.command.get_or_insert_with(|| command.to_owned());
                }
                failure
            })?;
        Ok((answer, changed))
    }

    fn dispatch(
        &mut self,
        permission: &Permission,
        actor: Actor,
        command: &str,
        args: Value,
        changed: &mut Vec<Changed>,
    ) -> Answer {
        let call = &mut Call {
            permission,
            actor: &actor,
            args: &args,
            changed,
        };
        match command {
            "status" => self.status(call),
            "pages" => self.pages_listed(call),
            "page read" => self.page_read(call),
            "page edit" => self.page_edit(call),
            "page new" => self.page_new(call),
            "chart read" => self.chart_read(call),
            "comment list" => self.comments_listed(call),
            "comment add" => self.comment_added(call),
            "comment reply" => self.comment_answered(call),
            "comment resolve" => self.comment_resolved(call),
            "templates" => self.templates_listed(call),
            "code read" => self.code_read(call),
            "code set" => self.code_set(call),
            "areas" => self.areas_listed(call),
            "tables" => self.tables_listed(call),
            "sources" => self.sources_listed(call),
            "table new" => self.table_new(call),
            "field add" => self.field_add(call),
            "field set" => self.field_set(call),
            "field rm" => self.field_rm(call),
            "option add" => self.option_add(call),
            "option set" => self.option_set(call),
            "option rm" => self.option_rm(call),
            "automation list" => self.automations_listed(call),
            "automation set" => self.automation_set(call),
            "table rows" => self.rows_listed(call),
            "table read" => self.table_read(call),
            "table export" => self.table_exported(call),
            "table template" => self.table_template_set(call),
            "view new" => self.view_new(call),
            "view tab" => self.view_tab(call),
            "view set" => self.view_set(call),
            "view rows" => self.view_rows(call),
            "row add" => self.row_add(call),
            "row set" => self.row_set(call),
            "row rm" => self.row_rm(call),
            "row move" => self.row_move(call),
            "row merge" => self.row_merge(call),
            "proposals" => self.proposals_listed(call),
            "routine add" => self.routine_add(call),
            "routines" => self.routines_listed(call),
            "history" => self.history_listed(call),
            "apps" => self.apps_listed(call),
            "app new" => self.app_new(call),
            "app read" => self.app_read(call),
            "app draft write" => self.app_draft_write(call),
            "app draft rm" => self.app_draft_rm(call),
            "app draft summary" => self.app_draft_summary(call),
            "app draft connect" => self.app_draft_connect(call),
            "app draft disconnect" => self.app_draft_disconnect(call),
            "app check" => self.app_check(call),
            "app press" => self.app_press(call),
            "app run" => self.app_run(call),
            other => Err(Failure::new(
                "unknown_command",
                format!("liq has no command named {other}."),
            )),
        }
    }

    pub fn import_target(
        &mut self,
        actor: &Actor,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<(AreaId, Option<PageId>), Failure> {
        let call = &mut Call {
            permission: &self.authority(actor)?,
            actor,
            args,
            changed,
        };
        self.placement(call)
    }

    pub(crate) fn may_read(&mut self, call: &Call, scope: &Scope) -> Result<bool, Failure> {
        Ok(self.permission_allows(call.permission, scope)?.read)
    }

    pub(crate) fn write_as(
        &mut self,
        call: &mut Call,
        mutation: Mutation,
    ) -> Result<Applied, Failure> {
        let applied = self.apply(Request {
            actor: call.actor.clone(),
            origin: Origin::Cli,
            mutation,
        })?;
        call.changed.extend(applied.changed.iter().cloned());
        Ok(applied)
    }

    fn status(&mut self, call: &Call) -> Answer {
        let Actor::Agent {
            profile,
            for_person,
            host,
            thread,
            ..
        } = call.actor
        else {
            return Err(Failure::new("not_allowed", "Liquid does not allow that."));
        };
        let grant = self
            .live_agent_grant(&agent_grant::key(host, thread))?
            .ok_or_else(no_grant)?;
        let role = match &grant.role {
            Some(role) => self.role(role)?.setup.name,
            None => String::new(),
        };
        let area = match &grant.area {
            Some(area) => self
                .areas()?
                .into_iter()
                .find(|known| known.id == *area)
                .map(|known| known.name),
            None => None,
        };
        let (workspace, _) = self.name_and_icon()?;
        Ok(json!({
            "workspace": workspace,
            "agent": profile.as_str(),
            "person": for_person.as_str(),
            "role": role,
            "area": area,
            "expires": grant.expires,
        }))
    }

    fn proposals_listed(&mut self, call: &Call) -> Answer {
        if let (Some(id), Actor::Agent { host, thread, .. }) = (call.text("wait")?, call.actor) {
            let state = self.proposal_state(host, thread, id);
            return match state {
                Ok(state) => Ok(json!({"proposal": id, "state": state})),
                Err(Error::NotFound) => Err(missing("Proposal of this thread")),
                Err(error) => Err(error.into()),
            };
        }
        let mut proposals = self.proposals_for(call.permission)?;
        proposals.retain(|proposal| proposal.actor == *call.actor);
        let listed = proposals.iter().map(|proposal| {
            json!({
                "id": proposal.id.to_string(),
                "description": proposal.description,
                "at": proposal.at,
            })
        });
        Ok(listed.collect())
    }

    fn history_listed(&mut self, call: &Call) -> Answer {
        let mine = call.is_set("mine")?;
        if !mine && !self.may_read(call, &Scope::Workspace)? {
            return Err(Failure::new(
                "denied",
                "The agent's Role does not allow reading the whole History; use --mine.",
            ));
        }
        let holds = format!("History lists at most {HISTORY_MAX} entries.");
        let query = EntryQuery {
            page: None,
            actor: mine.then(|| call.actor.clone()),
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit: call.limit("history", holds, HISTORY_MAX, HISTORY_DEFAULT)?,
        };
        let entries = self.entries_for(call.permission, &query, false)?.entries;
        let listed = entries.iter().map(|entry| {
            json!({
                "at": entry.at,
                "actor": crate::actor_label(&entry.actor),
                "origin": origin_name(&entry.origin),
                "title": entry.title,
                "actions": entry.actions.iter().map(ToString::to_string).collect::<Vec<_>>(),
            })
        });
        Ok(listed.collect())
    }
}
