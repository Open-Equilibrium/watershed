use std::collections::BTreeMap;

use liquid_channel::Failure;
use serde_json::{Value, json};

use crate::app_check::AppCheck;
use crate::cli::{answer, pick, required};
use crate::role::Scope;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{Actor, AppCall, BlockId, Changed, Created, Mutation, Origin, PageId, Permission};

const ENTRY: &str = "app.ts";
const UI: &str = "ui.tsx";

const STARTER_APP: &str = r#"import { action, app, query, table, text } from "liquid:app";

const items = table("Items", { name: text() });

export default app({
  tables: { items },
  queries: {
    names: query((db) => db.table(items).list().map((row) => row.fields.name)),
  },
  actions: {
    add: action({ description: "Add an item", args: { name: text() } }, (db, args) => {
      db.table(items).insert({ name: args.name });
    }),
  },
});
"#;

const STARTER_UI: &str = r#"import { Button, Stack, Table, useAction, useQuery } from "liquid:app";

export default function Items() {
  const names = useQuery("names") ?? [];
  const add = useAction("add");
  return (
    <Stack>
      <Button label="Add item" onPress={() => add({ name: "New item" })} />
      <Table columns={["Name"]} rows={names.map((name) => [name])} />
    </Stack>
  );
}
"#;

fn thread_of(actor: &Actor) -> Result<&str, Failure> {
    match actor {
        Actor::Agent { thread, .. } => Ok(thread),
        _ => Err(Failure::new("not_allowed", "Liquid does not allow that.")),
    }
}

impl<S: Store> Workspace<S> {
    fn app_pick(
        &mut self,
        permission: &Permission,
        given: &str,
    ) -> Result<(PageId, BlockId), Failure> {
        let apps = self.apps()?;
        let found: Vec<(String, String)> = apps
            .iter()
            .map(|app| (app.id.to_string(), app.name.clone()))
            .collect();
        let chosen = BlockId::parse(&pick(given, "App", &found)?)
            .ok_or_else(|| Failure::new("not_found", "No such App."))?;
        let page = apps
            .into_iter()
            .find(|app| app.id == chosen)
            .map(|app| app.page)
            .ok_or_else(|| Failure::new("not_found", "No such App."))?;
        let area = self.app_area(&chosen)?;
        if !self.app_allows(permission, &area, &chosen, None)?.read {
            return Err(Failure::new(
                "denied",
                "The agent's Role does not allow reading that App.",
            ));
        }
        Ok((page, chosen))
    }

    fn app_call(actor: &Actor, permission: &Permission) -> AppCall {
        AppCall {
            actor: actor.clone(),
            permission: permission.clone(),
            origin: Origin::Cli,
        }
    }

    pub(crate) fn app_new(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let page = self.page_id(permission, required(args, "page")?)?;
        let name = required(args, "name")?.to_owned();
        let files = BTreeMap::from([
            (ENTRY.to_owned(), STARTER_APP.to_owned()),
            (UI.to_owned(), STARTER_UI.to_owned()),
        ]);
        let made = self.write_as(
            actor,
            Mutation::CreateApp {
                page: page.clone(),
                after: None,
                name: name.clone(),
                entry: ENTRY.into(),
                files,
            },
            changed,
        )?;
        let Some(Created::Block { block, .. }) = made.created else {
            return Err(Failure::new("failed", "Liquid could not make the App."));
        };
        Ok(json!({
            "app": block.to_string(),
            "page": page.to_string(),
            "name": name,
            "ref": crate::workspace_markdown::block_link(&page, &block),
        }))
    }

    pub(crate) fn apps_listed(&mut self, permission: &Permission) -> Result<Value, Failure> {
        let mut listed = Vec::new();
        for app in self.apps()? {
            let area = self.app_area(&app.id)?;
            if !self.app_allows(permission, &area, &app.id, None)?.read {
                continue;
            }
            let (draft, versions) = self.app_state(&app.page, &app.id)?;
            let state = match draft {
                None => "none",
                Some(draft) if draft.check.is_some() => "checked",
                Some(_) => "unchecked",
            };
            let version = versions
                .iter()
                .find(|version| version.in_use)
                .map(|version| version.number);
            listed.push(json!({
                "id": app.id.to_string(),
                "name": app.name,
                "version": version,
                "draft": state,
            }));
        }
        Ok(Value::Array(listed))
    }

    pub(crate) fn app_read(
        &mut self,
        permission: &Permission,
        args: &Value,
    ) -> Result<Value, Failure> {
        let (page, block) = self.app_pick(permission, required(args, "app")?)?;
        let app = self.app(&page, &block)?;
        let summary = self.app_summary(&page, &block)?;
        let name = self
            .apps()?
            .into_iter()
            .find(|known| known.id == block)
            .map_or_else(String::new, |known| known.name);
        let versions: Vec<Value> = summary
            .versions
            .iter()
            .map(|version| {
                json!({
                    "number": version.number,
                    "summary": version.summary,
                    "author": version.author,
                    "at": version.at,
                    "in_use": version.in_use,
                })
            })
            .collect();
        let draft = match summary.draft {
            Some(draft) => {
                let mut connections = Vec::new();
                for change in &draft.connections {
                    let readable = match &change.table {
                        Some(table) => {
                            self.permission_allows(permission, &Scope::Table(table.clone()))?
                                .read
                        }
                        None => false,
                    };
                    connections.push(json!({
                        "alias": change.alias,
                        "table": change.table_name.clone().filter(|_| readable),
                    }));
                }
                Some(json!({
                    "files": draft.files,
                    "summary": draft.summary,
                    "check": draft.check,
                    "author": draft.author,
                    "changed": draft.changes.iter().map(|change| change.path.clone()).collect::<Vec<_>>(),
                    "connections": connections,
                }))
            }
            None => None,
        };
        Ok(json!({
            "app": block.to_string(),
            "page": page.to_string(),
            "name": name,
            "ref": crate::workspace_markdown::block_link(&page, &block),
            "files": app.files,
            "declaration": summary.declaration,
            "versions": versions,
            "draft": draft,
        }))
    }

    pub(crate) fn app_draft_write(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let (page, block) = self.app_pick(permission, required(args, "app")?)?;
        let applied = self.write_as(
            actor,
            Mutation::SetAppDraftFile {
                page,
                block,
                path: required(args, "path")?.to_owned(),
                text: required(args, "text")?.to_owned(),
            },
            changed,
        )?;
        Ok(answer(&applied))
    }

    pub(crate) fn app_draft_rm(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let (page, block) = self.app_pick(permission, required(args, "app")?)?;
        let applied = self.write_as(
            actor,
            Mutation::RemoveAppDraftFile {
                page,
                block,
                path: required(args, "path")?.to_owned(),
            },
            changed,
        )?;
        Ok(answer(&applied))
    }

    pub(crate) fn app_draft_connect(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let (page, block) = self.app_pick(permission, required(args, "app")?)?;
        let table = self.table_id(permission, required(args, "table")?)?;
        let applied = self.write_as(
            actor,
            Mutation::SetAppDraftConnection {
                page,
                block,
                alias: required(args, "alias")?.to_owned(),
                table,
            },
            changed,
        )?;
        Ok(answer(&applied))
    }

    pub(crate) fn app_draft_disconnect(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let (page, block) = self.app_pick(permission, required(args, "app")?)?;
        let applied = self.write_as(
            actor,
            Mutation::RemoveAppDraftConnection {
                page,
                block,
                alias: required(args, "alias")?.to_owned(),
            },
            changed,
        )?;
        Ok(answer(&applied))
    }

    pub(crate) fn app_draft_summary(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let (page, block) = self.app_pick(permission, required(args, "app")?)?;
        let applied = self.write_as(
            actor,
            Mutation::SetAppDraftSummary {
                page,
                block,
                summary: required(args, "summary")?.to_owned(),
            },
            changed,
        )?;
        Ok(answer(&applied))
    }

    pub(crate) fn app_check(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let thread = thread_of(actor)?.to_owned();
        let (page, block) = self.app_pick(permission, required(args, "app")?)?;
        if args.get("done").and_then(Value::as_bool).unwrap_or(false) {
            let (actions, presses) = self
                .checks
                .get(&(thread.clone(), block.clone()))
                .ok_or_else(|| {
                    Failure::new(
                        "no_check",
                        "Run app check first; a draft edit or a grant decision ends a check.",
                    )
                })?
                .passed()
                .map_err(|errors| Failure::new("check_failed", errors.join("\n")))?;
            let summary =
                format!("built, {actions} actions and {presses} clicks passed on test data");
            self.write_as(
                actor,
                Mutation::SetAppDraftCheck {
                    page,
                    block,
                    summary: summary.clone(),
                },
                changed,
            )?;
            return Ok(json!({"check": summary}));
        }
        let app = self.app(&page, &block)?;
        let (draft, _) = self.app_state(&page, &block)?;
        let (files, bindings) = match draft {
            Some(draft) => (draft.files, draft.bindings),
            None => (app.files.clone(), app.connections.clone()),
        };
        let session = AppCheck::open(
            self,
            page,
            block.clone(),
            Self::app_call(actor, permission),
            (&files, &bindings),
            &app.entry,
        )?;
        let report = session.report();
        self.admit_check((thread, block), session);
        Ok(report)
    }

    pub(crate) fn app_press(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
    ) -> Result<Value, Failure> {
        let thread = thread_of(actor)?.to_owned();
        let (_, block) = self.app_pick(permission, required(args, "app")?)?;
        let element = required(args, "element")?;
        let handler: u64 = element
            .trim_start_matches('#')
            .parse()
            .map_err(|_| Failure::new("usage", "An element is #id, as app check lists it."))?;
        let value = args.get("value").and_then(Value::as_str).map(str::to_owned);
        let session = self.checks.get_mut(&(thread, block)).ok_or_else(|| {
            Failure::new(
                "no_check",
                "Run app check first; a draft edit or a grant decision ends a check.",
            )
        })?;
        session.press(handler, value)?;
        Ok(session.report())
    }

    pub(crate) fn app_run(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let (page, block) = self.app_pick(permission, required(args, "app")?)?;
        let call = Self::app_call(actor, permission);
        let run = self.run_action(
            &page,
            &block,
            &call,
            required(args, "action")?,
            args.get("args").cloned().unwrap_or_else(|| json!({})),
        )?;
        let mut answer = json!({"result": run.value});
        if let Some(applied) = &run.applied {
            changed.extend(applied.changed.iter().cloned());
            answer["action"] = json!(applied.action.to_string());
            if let Some(Created::Proposal(proposal)) = &applied.created {
                answer["proposal"] = json!(proposal.to_string());
            }
        }
        Ok(answer)
    }
}
