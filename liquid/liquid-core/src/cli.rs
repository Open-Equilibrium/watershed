use liquid_channel::{CODE_LINK, Failure, HISTORY_DEFAULT, HISTORY_MAX, ROWS_DEFAULT, ROWS_MAX};
use serde_json::{Value, json};

use crate::agent::{Gate, OTHER_AGENTS};
use crate::agent_grant::GrantState;
use crate::database::{self, Database, Field};
use crate::database_query::{Filter, GroupUnit, Match, RowQuery, Sort};
use crate::role::Scope;
use crate::row_json::row_fields;
use crate::store::Store;
use crate::workspace::Written;
use crate::workspace_commit::Turn;
use crate::{
    Actor, AgentProfileId, Applied, AreaId, BlockId, CapabilityRef, Cell, Changed, Created,
    EntryQuery, Error, FieldId, FieldKind, Mutation, Origin, PageId, Permission, Place, Repository,
    Request, Row, RowId, SourceKind, Workspace, github_view, source_link,
};

const PRIVATE_AREA: &str = "Private";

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
            Error::Conflict | Error::Changed => {
                Failure::new("conflict", "A later change got there first.")
            }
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

fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

pub(crate) fn required<'a>(args: &'a Value, key: &str) -> Result<&'a str, Failure> {
    text(args, key).ok_or_else(|| Failure::new("usage", format!("The argument {key} is missing.")))
}

fn strings(args: &Value, key: &str) -> Result<Vec<String>, Failure> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| Failure::new("usage", format!("{key} takes text")))
            })
            .collect(),
        Some(_) => Err(Failure::new("usage", format!("{key} takes a list of text"))),
    }
}

fn split(pair: &str, separator: char) -> Result<(&str, &str), Failure> {
    pair.split_once(separator)
        .ok_or_else(|| Failure::new("usage", format!("{pair} is not {separator}-separated")))
}

pub(crate) fn pick(given: &str, noun: &str, found: &[(String, String)]) -> Result<String, Failure> {
    if let Some((id, _)) = found.iter().find(|(id, _)| id == given) {
        return Ok(id.clone());
    }
    let named: Vec<&String> = found
        .iter()
        .filter(|(_, name)| name == given)
        .map(|(id, _)| id)
        .collect();
    match named.as_slice() {
        [only] => Ok((*only).clone()),
        [] => Err(Failure::new(
            "not_found",
            format!("No {noun} with the id or name {given}."),
        )),
        many => Err(Failure::new(
            "ambiguous",
            format!(
                "More than one {noun} is named {given}: {}.",
                many.iter()
                    .map(|id| id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )),
    }
}

fn cell_of(field: &Field, text: &str) -> Result<Cell, Failure> {
    let wrong = || {
        Failure::new(
            "bad_value",
            format!("{text} is no value for {}.", field.name),
        )
    };
    Ok(match field.kind {
        FieldKind::Text => Cell::Text(text.to_owned()),
        FieldKind::Date => Cell::Date(text.to_owned()),
        FieldKind::Number => Cell::Number(text.parse::<f64>().map_err(|_| wrong())?),
        FieldKind::Checkbox => Cell::Checkbox(match text {
            "true" => true,
            "false" => false,
            _ => return Err(wrong()),
        }),
        FieldKind::Select => {
            let option = field
                .options
                .iter()
                .find(|option| option.name == text)
                .ok_or_else(wrong)?;
            Cell::Select(option.id.clone())
        }
        _ => {
            return Err(Failure::new(
                "unsupported",
                format!("The field {} cannot be set from the CLI.", field.name),
            ));
        }
    })
}

fn row_json(database: &Database, row: &Row, hidden: &[FieldId]) -> Value {
    let (cells, withheld) = row_fields(database, row, hidden);
    let mut listed = json!({"id": row.id.to_string(), "cells": cells});
    if !withheld.is_empty() {
        listed["hidden"] = json!(withheld);
    }
    listed
}

impl<S: Store> Workspace<S> {
    pub fn agent_actor(
        &mut self,
        thread: &str,
        profile: Option<&AgentProfileId>,
        changed: &mut Vec<Changed>,
    ) -> Result<Actor, Failure> {
        let profile = profile
            .cloned()
            .unwrap_or_else(|| AgentProfileId::new(OTHER_AGENTS));
        let actor = Actor::Agent {
            profile,
            for_person: self.owner().clone(),
            thread: thread.to_owned(),
        };
        match self.authority(&actor) {
            Ok(_) => Ok(actor),
            Err(Error::NoGrant) => {
                if self.request_agent_grant(&actor)? {
                    changed.push(Changed::Workspace);
                }
                Err(no_grant())
            }
            Err(error) => Err(error.into()),
        }
    }

    fn request_agent_grant(&mut self, actor: &Actor) -> Result<bool, Failure> {
        let Actor::Agent {
            profile, thread, ..
        } = actor
        else {
            return Ok(false);
        };
        match self.agent_grant(thread)?.map(|grant| grant.state) {
            Some(GrantState::Requested) => return Ok(false),
            Some(GrantState::Denied) => {
                return Err(Failure::new("denied", "The person denied this thread."));
            }
            _ => {}
        }
        let permission = Permission::Role(self.agent_role(profile)?);
        let mutation = Mutation::RequestAgentGrant {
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
            .dispatch(actor, command, args, &mut changed)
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
        actor: Actor,
        command: &str,
        args: Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let permission = self.authority(&actor)?;
        let answer = match command {
            "status" => self.status(&actor)?,
            "pages" => self.pages_listed(&permission)?,
            "page read" => self.page_read(&permission, &args)?,
            "page new" => self.page_new(&actor, &permission, &args, changed)?,
            "code read" => self.code_read(&permission, &args)?,
            "code set" => self.code_set(&actor, &permission, &args, changed)?,
            "tables" => self.tables_listed(&permission)?,
            "sources" => self.sources_listed(&permission)?,
            "table rows" => self.table_listed_rows(&permission, &args)?,
            "table read" => self.table_read(&permission, &args)?,
            "row add" => self.row_add(&actor, &permission, &args, changed)?,
            "row set" => self.row_set(&actor, &permission, &args, changed)?,
            "row rm" => self.row_rm(&actor, &permission, &args, changed)?,
            "proposals" => self.proposals_of(&actor)?,
            "history" => self.history_listed(&actor, &permission, &args)?,
            "apps" => self.apps_listed(&permission)?,
            "app new" => self.app_new(&actor, &permission, &args, changed)?,
            "app read" => self.app_read(&permission, &args)?,
            "app draft write" => self.app_draft_write(&actor, &permission, &args, changed)?,
            "app draft rm" => self.app_draft_rm(&actor, &permission, &args, changed)?,
            "app draft summary" => self.app_draft_summary(&actor, &permission, &args, changed)?,
            "app draft connect" => self.app_draft_connect(&actor, &permission, &args, changed)?,
            "app draft disconnect" => {
                self.app_draft_disconnect(&actor, &permission, &args, changed)?
            }
            "app check" => self.app_check(&actor, &permission, &args, changed)?,
            "app press" => self.app_press(&actor, &permission, &args)?,
            "app run" => self.app_run(&actor, &permission, &args, changed)?,
            other => {
                return Err(Failure::new(
                    "unknown_command",
                    format!("liq has no command named {other}."),
                ));
            }
        };
        Ok(answer)
    }

    pub fn import_target(
        &mut self,
        actor: &Actor,
        under: Option<&str>,
        changed: &mut Vec<Changed>,
    ) -> Result<(AreaId, Option<PageId>), Failure> {
        let permission = self.authority(actor)?;
        self.placement(actor, &permission, under, changed)
    }

    fn status(&mut self, actor: &Actor) -> Result<Value, Failure> {
        let Actor::Agent {
            profile,
            for_person,
            thread,
        } = actor
        else {
            return Err(Failure::new("not_allowed", "Liquid does not allow that."));
        };
        let grant = self.live_agent_grant(thread)?.ok_or_else(no_grant)?;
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

    fn readable_pages(
        &mut self,
        permission: &Permission,
    ) -> Result<Vec<(PageId, String)>, Failure> {
        let mut found = Vec::new();
        for area in self.areas()? {
            for page in self.pages(&area.id)? {
                if self
                    .permission_allows(permission, &Scope::Page(page.id.clone()))?
                    .read
                {
                    found.push((page.id, page.title));
                }
            }
        }
        Ok(found)
    }

    fn pages_listed(&mut self, permission: &Permission) -> Result<Value, Failure> {
        let mut listed = Vec::new();
        for area in self.areas()? {
            for page in self.pages(&area.id)? {
                if self
                    .permission_allows(permission, &Scope::Page(page.id.clone()))?
                    .read
                {
                    listed.push(json!({
                        "id": page.id.to_string(),
                        "title": page.title,
                        "parent": page.parent.map(|parent| parent.to_string()),
                        "area": area.id.to_string(),
                    }));
                }
            }
        }
        Ok(Value::Array(listed))
    }

    pub(crate) fn page_id(
        &mut self,
        permission: &Permission,
        given: &str,
    ) -> Result<PageId, Failure> {
        let found: Vec<(String, String)> = self
            .readable_pages(permission)?
            .into_iter()
            .map(|(id, title)| (id.to_string(), title))
            .collect();
        let chosen = pick(given, "Page", &found)?;
        PageId::parse(&chosen).ok_or_else(|| Failure::new("not_found", "No such Page."))
    }

    fn page_read(&mut self, permission: &Permission, args: &Value) -> Result<Value, Failure> {
        let page = self.page_id(permission, required(args, "page")?)?;
        let export = self.export_markdown_as(permission, &page, false)?;
        let left_out: Vec<Value> = export
            .left_out
            .iter()
            .map(|left| json!({"kind": left.kind.name(), "name": left.name}))
            .collect();
        let markdown = export
            .files
            .into_iter()
            .next()
            .map(|file| file.text)
            .unwrap_or_default();
        Ok(json!({"page": page.to_string(), "markdown": markdown, "left_out": left_out}))
    }

    fn page_new(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let title = required(args, "title")?.to_owned();
        let (area, parent) = self.placement(actor, permission, text(args, "under"), changed)?;
        let applied = self.write_as(
            actor,
            Mutation::CreatePage {
                id: None,
                area,
                parent,
                title,
            },
            changed,
        )?;
        Ok(match applied.created {
            Some(Created::Page(page)) => {
                json!({"action": applied.action.to_string(), "page": page.to_string()})
            }
            _ => answer(&applied),
        })
    }

    fn readable_codes(
        &mut self,
        permission: &Permission,
    ) -> Result<Vec<(BlockId, String)>, Failure> {
        let Some(content) = self.capability_content()? else {
            return Ok(Vec::new());
        };
        if !self
            .permission_allows(permission, &Scope::Area(content.area.clone()))?
            .read
        {
            return Ok(Vec::new());
        }
        Ok(content
            .items
            .into_iter()
            .filter_map(|held| Some((held.id.code().ok()?.clone(), held.name)))
            .collect())
    }

    fn code_id(&mut self, permission: &Permission, given: &str) -> Result<BlockId, Failure> {
        let given = given.strip_prefix(CODE_LINK).unwrap_or(given);
        let found: Vec<(String, String)> = self
            .readable_codes(permission)?
            .into_iter()
            .map(|(id, name)| (id.to_string(), name))
            .collect();
        let chosen = pick(given, "Code document", &found)?;
        BlockId::parse(&chosen).ok_or_else(|| Failure::new("not_found", "No such Code document."))
    }

    fn code_read(&mut self, permission: &Permission, args: &Value) -> Result<Value, Failure> {
        let code = self.code_id(permission, required(args, "code")?)?;
        let text = self.code_text(&code)?;
        let (_, name) = self
            .capability_label(&CapabilityRef::Code(code.clone()))
            .ok_or(Error::NotFound)?;
        Ok(json!({"code": code.to_string(), "name": name, "text": text}))
    }

    fn code_set(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let code = self.code_id(permission, required(args, "code")?)?;
        let text = required(args, "text")?.to_owned();
        let applied = self.write_as(actor, Mutation::SetCodeText { code, text }, changed)?;
        Ok(answer(&applied))
    }

    pub(crate) fn placement(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        under: Option<&str>,
        changed: &mut Vec<Changed>,
    ) -> Result<(AreaId, Option<PageId>), Failure> {
        match under {
            Some(given) => {
                let page = self.page_id(permission, given)?;
                Ok((self.area_of(&page)?, Some(page)))
            }
            None => {
                if let Some(area) = self.areas()?.into_iter().next() {
                    return Ok((area.id, None));
                }
                let applied = self.write_as(
                    actor,
                    Mutation::CreateArea {
                        id: None,
                        name: PRIVATE_AREA.into(),
                    },
                    changed,
                )?;
                match applied.created {
                    Some(Created::Area(area)) => Ok((area, None)),
                    _ => Err(Failure::new("failed", "Liquid could not make an area.")),
                }
            }
        }
    }

    fn sources_listed(&mut self, permission: &Permission) -> Result<Value, Failure> {
        let mut listed = Vec::new();
        for area in self.areas()? {
            for source in self.sources(&area.id)? {
                let SourceKind::Repository { owner, name } = source.kind else {
                    continue;
                };
                if !self
                    .permission_allows(permission, &Scope::Source(source.id.clone()))?
                    .read
                {
                    continue;
                }
                let repository = Repository { owner, name };
                let mut tabs = Vec::new();
                for tab in self.source_tabs(&source.id)? {
                    let view = github_view(&repository, tab.list, &tab.setup.filters);
                    tabs.push(json!({
                        "id": tab.id.to_string(),
                        "list": tab.list.key(),
                        "name": tab.name,
                        "link": source_link(&source.id, tab.list, &tab.id),
                        "url": view.url,
                        "partly": view.partly,
                    }));
                }
                listed.push(json!({
                    "id": source.id.to_string(),
                    "name": source.name,
                    "repository": format!("{}/{}", repository.owner, repository.name),
                    "tabs": tabs,
                }));
            }
        }
        Ok(Value::Array(listed))
    }

    fn tables_listed(&mut self, permission: &Permission) -> Result<Value, Failure> {
        let mut listed = Vec::new();
        for table in self.tables()? {
            if self
                .permission_allows(permission, &Scope::Table(table.id.clone()))?
                .read
            {
                listed.push(json!({
                    "id": table.id.to_string(),
                    "name": table.name,
                    "area": table.area.to_string(),
                }));
            }
        }
        Ok(Value::Array(listed))
    }

    pub(crate) fn table_id(
        &mut self,
        permission: &Permission,
        given: &str,
    ) -> Result<BlockId, Failure> {
        let mut found = Vec::new();
        for table in self.tables()? {
            if self
                .permission_allows(permission, &Scope::Table(table.id.clone()))?
                .read
            {
                found.push((table.id.to_string(), table.name));
            }
        }
        let chosen = pick(given, "Table", &found)?;
        BlockId::parse(&chosen).ok_or_else(|| Failure::new("not_found", "No such Table."))
    }

    fn table_read(&mut self, permission: &Permission, args: &Value) -> Result<Value, Failure> {
        let table = self.table_id(permission, required(args, "table")?)?;
        let database = self
            .database(&table)?
            .ok_or_else(|| Failure::new("not_found", "No such Table."))?;
        let fields: Vec<Value> = database
            .fields
            .iter()
            .map(|field| {
                let mut value = json!({
                    "id": field.id.to_string(),
                    "name": field.name,
                    "kind": database::kind_name(field.kind),
                });
                if !field.options.is_empty() {
                    value["options"] = json!(
                        field
                            .options
                            .iter()
                            .map(|option| option.name.clone())
                            .collect::<Vec<_>>()
                    );
                }
                if !field.formula.is_empty() {
                    value["formula"] = json!(field.formula);
                }
                value
            })
            .collect();
        let mut views = Vec::new();
        for (page, _) in self.readable_pages(permission)? {
            let count = self.view_count(&page)?;
            for view in self.views(&page, 0, count)? {
                if view.block != table {
                    continue;
                }
                let tabs: Vec<Value> = view
                    .tabs
                    .iter()
                    .map(|tab| json!({"name": tab.setup.name, "layout": tab.setup.layout.key()}))
                    .collect();
                views.push(json!({
                    "id": view.id.to_string(),
                    "page": page.to_string(),
                    "title": view.title,
                    "tabs": tabs,
                }));
            }
        }
        Ok(json!({
            "id": table.to_string(),
            "name": database.name,
            "fields": fields,
            "views": views,
        }))
    }

    fn table_listed_rows(
        &mut self,
        permission: &Permission,
        args: &Value,
    ) -> Result<Value, Failure> {
        let table = self.table_id(permission, required(args, "table")?)?;
        let database = self
            .database(&table)?
            .ok_or_else(|| Failure::new("not_found", "No such Table."))?;
        let limit = match args.get("limit").and_then(Value::as_u64) {
            Some(0) => {
                return Err(Failure::new(
                    "usage",
                    "table rows --limit takes at least 1 row.",
                ));
            }
            Some(limit) if limit as usize > ROWS_MAX => {
                return Err(Failure::limit(
                    "limit",
                    format!("A page holds at most {ROWS_MAX} rows."),
                    ROWS_MAX,
                    Some("table rows"),
                ));
            }
            Some(limit) => limit as usize,
            None => ROWS_DEFAULT,
        };
        let start = match text(args, "cursor") {
            Some(cursor) => cursor
                .parse::<usize>()
                .map_err(|_| Failure::new("usage", "The cursor is not one from table rows."))?,
            None => 0,
        };
        let hidden = self.hidden_fields(permission, &table, &database, &[])?;
        let mut filters = Vec::new();
        for pair in strings(args, "where")? {
            let (name, value) = split(&pair, '=')?;
            let field = readable_field(&database, &hidden, name)?;
            filters.push(Filter {
                field: field.id.clone(),
                matches: Match::Is(cell_of(field, value)?),
            });
        }
        let mut sorts = Vec::new();
        for spec in strings(args, "sort")? {
            let (name, descending) = match spec.split_once(':') {
                Some((name, "desc")) => (name.to_owned(), true),
                Some((name, _)) => (name.to_owned(), false),
                None => (spec.clone(), false),
            };
            sorts.push(Sort {
                field: readable_field(&database, &hidden, &name)?.id.clone(),
                descending,
            });
        }
        let query = RowQuery {
            sorts,
            filters,
            unit: GroupUnit::default(),
            within: None,
            start,
            limit,
            search: None,
            totals: Vec::new(),
        };
        let page = self.rows(&table, &query)?;
        let next = start + page.rows.len();
        let cursor = (next < page.count).then(|| next.to_string());
        Ok(json!({
            "rows": page.rows.iter().map(|row| row_json(&database, row, &hidden)).collect::<Vec<_>>(),
            "count": page.count,
            "cursor": cursor,
        }))
    }

    fn row_add(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let table = self.table_id(permission, required(args, "table")?)?;
        let database = self
            .database(&table)?
            .ok_or_else(|| Failure::new("not_found", "No such Table."))?;
        let cells = set_cells(&database, args)?;
        let add = Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells,
        };
        if matches!(&add, Mutation::AddRow { cells, .. } if !cells.is_empty())
            && self.gate(permission, &add)? == Gate::Propose
        {
            return Err(Failure::new(
                "refused",
                "This thread's Role only proposes rows, so a row cannot be added with values here.",
            ));
        }
        let added = self.write_as(actor, add, changed)?;
        Ok(match &added.created {
            Some(Created::Row(row)) => with_row(answer(&added), row),
            _ => answer(&added),
        })
    }

    fn row_set(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let table = self.table_id(permission, required(args, "table")?)?;
        let row = RowId::parse(required(args, "row")?)
            .ok_or_else(|| Failure::new("not_found", "No row with that id."))?;
        let database = self
            .database(&table)?
            .ok_or_else(|| Failure::new("not_found", "No such Table."))?;
        let cells = set_cells(&database, args)?;
        if cells.is_empty() {
            return Ok(Value::Null);
        }
        let applied = self.write_as(
            actor,
            Mutation::SetCells {
                block: table,
                row,
                cells,
            },
            changed,
        )?;
        Ok(answer(&applied))
    }

    fn row_rm(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let table = self.table_id(permission, required(args, "table")?)?;
        let row = RowId::parse(required(args, "row")?)
            .ok_or_else(|| Failure::new("not_found", "No row with that id."))?;
        let applied = self.write_as(actor, Mutation::RemoveRow { block: table, row }, changed)?;
        Ok(answer(&applied))
    }

    pub(crate) fn write_as(
        &mut self,
        actor: &Actor,
        mutation: Mutation,
        changed: &mut Vec<Changed>,
    ) -> Result<Applied, Failure> {
        let applied = self.apply(Request {
            actor: actor.clone(),
            origin: Origin::Cli,
            mutation,
        })?;
        changed.extend(applied.changed.iter().cloned());
        Ok(applied)
    }

    fn proposals_of(&mut self, actor: &Actor) -> Result<Value, Failure> {
        let listed: Vec<Value> = self
            .proposals()?
            .into_iter()
            .filter(|proposal| proposal.actor == *actor)
            .map(|proposal| {
                json!({
                    "id": proposal.id.to_string(),
                    "description": proposal.description,
                    "at": proposal.at,
                })
            })
            .collect();
        Ok(Value::Array(listed))
    }

    fn history_listed(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
    ) -> Result<Value, Failure> {
        let mine = args.get("mine").and_then(Value::as_bool).unwrap_or(false);
        if !mine && !self.permission_allows(permission, &Scope::Workspace)?.read {
            return Err(Failure::new(
                "denied",
                "The agent's Role does not allow reading the whole History; use --mine.",
            ));
        }
        let limit = match args.get("limit").and_then(Value::as_u64) {
            Some(limit) if limit as usize > HISTORY_MAX => {
                return Err(Failure::limit(
                    "limit",
                    format!("History lists at most {HISTORY_MAX} entries."),
                    HISTORY_MAX,
                    Some("history"),
                ));
            }
            Some(limit) => limit as usize,
            None => HISTORY_DEFAULT,
        };
        let query = EntryQuery {
            page: None,
            actor: mine.then(|| actor.clone()),
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit,
        };
        let entries = self.entries(&query)?.entries;
        Ok(Value::Array(
            entries
                .into_iter()
                .map(|entry| {
                    json!({
                        "at": entry.at,
                        "actor": crate::actor_label(&entry.actor),
                        "origin": origin_name(&entry.origin),
                        "title": entry.title,
                        "actions": entry.actions.iter().map(ToString::to_string).collect::<Vec<_>>(),
                    })
                })
                .collect(),
        ))
    }
}

fn field_named<'a>(database: &'a Database, name: &str) -> Result<&'a Field, Failure> {
    database
        .fields
        .iter()
        .find(|field| field.id.as_str() == name || field.name == name)
        .ok_or_else(|| Failure::new("not_found", format!("No field named {name}.")))
}

fn readable_field<'a>(
    database: &'a Database,
    hidden: &[FieldId],
    name: &str,
) -> Result<&'a Field, Failure> {
    let field = field_named(database, name)?;
    if hidden.contains(&field.id) {
        return Err(Failure::new(
            "denied",
            format!(
                "The agent's Role does not allow read on {}, so rows cannot be sorted or filtered by it.",
                field.name
            ),
        ));
    }
    Ok(field)
}

fn set_cells(database: &Database, args: &Value) -> Result<Vec<(FieldId, Cell)>, Failure> {
    strings(args, "set")?
        .iter()
        .map(|pair| {
            let (name, value) = split(pair, '=')?;
            let field = field_named(database, name)?;
            Ok((field.id.clone(), cell_of(field, value)?))
        })
        .collect()
}

pub(crate) fn answer(applied: &Applied) -> Value {
    match &applied.created {
        Some(Created::Proposal(proposal)) => json!({"proposal": proposal.to_string()}),
        _ => json!({"action": applied.action.to_string()}),
    }
}

fn with_row(mut value: Value, row: &RowId) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("row".into(), json!(row.to_string()));
    }
    value
}
