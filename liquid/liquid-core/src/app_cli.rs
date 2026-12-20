use std::collections::BTreeMap;

use liquid_channel::Failure;
use serde_json::{Value, json};

use crate::app::AppEntry;
use crate::app_check::AppCheck;
use crate::cli::{answer, pick, required};
use crate::role::Scope;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{Actor, AppCall, BlockId, Changed, Created, Mutation, Origin, Permission};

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

fn no_check() -> Failure {
    Failure::new(
        "no_check",
        "Run app check first; a draft edit or a grant decision ends a check.",
    )
}

macro_rules! draft_command {
    ($method:ident, $mutation:ident, $($field:ident),+) => {
        pub(crate) fn $method(
            &mut self,
            actor: &Actor,
            permission: &Permission,
            args: &Value,
            changed: &mut Vec<Changed>,
        ) -> Result<Value, Failure> {
            let app = self.app_pick(permission, args)?;
            let mutation = Mutation::$mutation {
                page: app.page,
                block: app.id,
                $($field: required(args, stringify!($field))?.to_owned(),)+
            };
            Ok(answer(&self.write_as(actor, mutation, changed)?))
        }
    };
}

impl<S: Store> Workspace<S> {
    fn app_pick(&mut self, permission: &Permission, args: &Value) -> Result<AppEntry, Failure> {
        let given = required(args, "app")?;
        let apps = self.apps()?;
        let found: Vec<(String, String)> = apps
            .iter()
            .map(|app| (app.id.to_string(), app.name.clone()))
            .collect();
        let chosen = BlockId::parse(&pick(given, "App", &found)?)
            .ok_or_else(|| Failure::new("not_found", "No such App."))?;
        let app = apps
            .into_iter()
            .find(|app| app.id == chosen)
            .ok_or_else(|| Failure::new("not_found", "No such App."))?;
        let area = self.app_area(&chosen)?;
        if !self.app_allows(permission, &area, &chosen, None)?.read {
            return Err(Failure::new(
                "denied",
                "The agent's Role does not allow reading that App.",
            ));
        }
        Ok(app)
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
            self.app_on(&app.page, &app.id)?;
            let state = match self.app_draft(&app.id)? {
                None => "none",
                Some(draft) if draft.check.is_some() => "checked",
                Some(_) => "unchecked",
            };
            let version = self
                .app_versions(&app.id)?
                .into_iter()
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
        let AppEntry {
            page,
            id: block,
            name,
        } = self.app_pick(permission, args)?;
        let app = self.app(&page, &block)?;
        let summary = self.summarize_app(&block, &app)?;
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

    draft_command!(app_draft_write, SetAppDraftFile, path, text);
    draft_command!(app_draft_rm, RemoveAppDraftFile, path);
    draft_command!(app_draft_disconnect, RemoveAppDraftConnection, alias);
    draft_command!(app_draft_summary, SetAppDraftSummary, summary);

    pub(crate) fn app_draft_connect(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let AppEntry {
            page, id: block, ..
        } = self.app_pick(permission, args)?;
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

    pub(crate) fn app_check(
        &mut self,
        actor: &Actor,
        permission: &Permission,
        args: &Value,
        changed: &mut Vec<Changed>,
    ) -> Result<Value, Failure> {
        let thread = thread_of(actor)?.to_owned();
        let AppEntry {
            page, id: block, ..
        } = self.app_pick(permission, args)?;
        if args.get("done").and_then(Value::as_bool).unwrap_or(false) {
            let (actions, presses) = self
                .checks
                .get(&(thread.clone(), block.clone()))
                .ok_or_else(no_check)?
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
        let (files, bindings) = match self.app_draft(&block)? {
            Some(draft) => (draft.files, draft.bindings),
            None => (app.files, app.connections),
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
        let block = self.app_pick(permission, args)?.id;
        let element = required(args, "element")?;
        let handler: u64 = element
            .trim_start_matches('#')
            .parse()
            .map_err(|_| Failure::new("usage", "An element is #id, as app check lists it."))?;
        let value = args.get("value").and_then(Value::as_str).map(str::to_owned);
        let session = self.checks.get_mut(&(thread, block)).ok_or_else(no_check)?;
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
        let AppEntry {
            page, id: block, ..
        } = self.app_pick(permission, args)?;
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
