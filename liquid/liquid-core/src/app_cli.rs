use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use liquid_app_runtime::is_asset;
use liquid_channel::Failure;
use serde_json::{Value, json};

use crate::app_checks::CheckRun;
use crate::app_copy::CopySource;
use crate::app_render::AppRender;
use crate::cli::{Answer, Call, answer, missing, pick, usage};
use crate::role::Scope;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{
    ActionRun, Actor, AppAsset, AppBlock, AppCall, AppEntry, AppFiles, AppLease, AppLoad, BlockId,
    Changed, Created, Mutation, Origin, PageId, agent_grant,
};

const ENTRY: &str = "app.ts";

fn assets(files: &AppFiles) -> Value {
    let listed = files.assets.iter().map(|(path, asset)| {
        let dots = asset.dots().map(|(width, height)| json!([width, height]));
        let told = json!({"id": asset.attachment, "size": asset.size, "dots": dots});
        (path.clone(), told)
    });
    Value::Object(listed.collect())
}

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

const STARTER_UI: &str = r#"import { useAction, useQuery } from "liquid:app";

export default function Items() {
  const names = useQuery("names") ?? [];
  const add = useAction("add");
  return (
    <main>
      <button onClick={() => add({ name: "New item" })}>Add item</button>
      <ul>{names.map((name, index) => <li key={index}>{name}</li>)}</ul>
    </main>
  );
}
"#;

fn thread_of(actor: &Actor) -> Result<String, Failure> {
    match actor {
        Actor::Agent { host, thread, .. } => Ok(agent_grant::key(host, thread)),
        _ => Err(Failure::new("not_allowed", "Liquid does not allow that.")),
    }
}

macro_rules! draft_command {
    ($method:ident, $mutation:ident, $($field:ident),+) => {
        pub(crate) fn $method(&mut self, call: &mut Call) -> Answer {
            let app = self.app_pick(call)?;
            let mutation = Mutation::$mutation {
                page: app.page,
                block: app.id,
                $($field: call.required(stringify!($field))?.to_owned(),)+
            };
            Ok(answer(&self.write_as(call, mutation)?))
        }
    };
}

impl<S: Store> Workspace<S> {
    fn app_pick(&mut self, call: &Call) -> Result<AppEntry, Failure> {
        let given = call.required("app")?;
        let mut apps = Vec::new();
        for app in self.apps()? {
            if self.app_readable(call.permission, &app.id)? {
                apps.push(app);
            }
        }
        let named = apps.iter().map(|app| (app.id.clone(), app.name.clone()));
        let chosen = pick(given, "App", named.collect())?;
        let app = apps.into_iter().find(|app| app.id == chosen);
        app.ok_or_else(|| missing("App"))
    }

    fn app_call(call: &Call) -> AppCall {
        AppCall {
            actor: call.actor.clone(),
            permission: call.permission.clone(),
            origin: Origin::Cli,
        }
    }

    pub(crate) fn app_new(&mut self, call: &mut Call) -> Answer {
        let page = self.any_page_id(call, call.required("page")?)?;
        let name = call.required("name")?.to_owned();
        let files = BTreeMap::from([
            (ENTRY.to_owned(), STARTER_APP.to_owned()),
            (UI.to_owned(), STARTER_UI.to_owned()),
        ]);
        let made = self.write_as(
            call,
            Mutation::CreateApp {
                page: page.clone(),
                after: None,
                name: name.clone(),
                entry: ENTRY.into(),
                files,
            },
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

    pub(crate) fn apps_listed(&mut self, call: &Call) -> Answer {
        let mut listed = Vec::new();
        for app in self.apps()? {
            if !self.app_readable(call.permission, &app.id)? {
                continue;
            }
            match self.app_on(&app.page, &app.id) {
                Err(crate::Error::NotFound) => continue,
                shown => shown?,
            }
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

    pub(crate) fn app_read(&mut self, call: &Call) -> Answer {
        let AppEntry {
            page,
            id: block,
            name,
        } = self.app_pick(call)?;
        let app = self.app(&page, &block)?;
        if let Some(path) = call.text("save")? {
            return self.asset_part(call, &block, &app, path);
        }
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
                        Some(table) => self.may_read(call, &Scope::Table(table.clone()))?,
                        None => false,
                    };
                    connections.push(json!({
                        "alias": change.alias,
                        "table": change.table_name.clone().filter(|_| readable),
                    }));
                }
                Some(json!({
                    "files": draft.files.texts,
                    "assets": assets(&draft.files),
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
            "files": app.files.texts,
            "assets": assets(&app.files),
            "declaration": summary.declaration,
            "versions": versions,
            "draft": draft,
        }))
    }

    fn asset_part(&mut self, call: &Call, block: &BlockId, app: &AppBlock, path: &str) -> Answer {
        let draft = self.app_draft(block)?;
        let files = draft.as_ref().map_or(&app.files, |draft| &draft.files);
        let asset = files.assets.get(path);
        let asset = asset.ok_or_else(|| missing("picture or font in that App"))?;
        let index = call.args.get("part").and_then(Value::as_u64).unwrap_or(0);
        let part = self.attachment_part(&asset.attachment, index)?;
        let part = part.ok_or_else(|| missing("part of that file"))?;
        Ok(json!({"id": asset.attachment, "size": asset.size, "bytes": STANDARD.encode(part)}))
    }

    pub fn asset_target(&mut self, actor: &Actor, args: &Value) -> Result<String, Failure> {
        let call = Call {
            permission: &self.authority(actor)?,
            actor,
            args,
            changed: &mut Vec::new(),
        };
        let app = self.app_pick(&call)?.id;
        self.draft_gate(call.permission, &app)?;
        let path = call.required("path")?;
        if !is_asset(path) {
            return Err(usage("Only a picture or font is sent as a file."));
        }
        Ok(path.to_owned())
    }

    pub fn write_asset(
        &mut self,
        actor: &Actor,
        args: &Value,
        asset: AppAsset,
    ) -> Result<(Value, Vec<Changed>), Failure> {
        let mut changed = Vec::new();
        let attachment = asset.attachment.clone();
        let written = self.authority(actor).map_err(Failure::from);
        let written = written.and_then(|permission| {
            let call = &mut Call {
                permission: &permission,
                actor,
                args,
                changed: &mut changed,
            };
            let AppEntry { page, id, .. } = self.app_pick(call)?;
            let mutation = Mutation::SetAppDraftAsset {
                page,
                block: id,
                path: call.required("path")?.to_owned(),
                asset,
            };
            Ok(answer(&self.write_as(call, mutation)?))
        });
        if written.is_err() {
            self.forget_unused(vec![attachment])?;
        }
        Ok((written?, changed))
    }

    draft_command!(app_draft_write, SetAppDraftFile, path, text);
    draft_command!(app_draft_rm, RemoveAppDraftFile, path);
    draft_command!(app_draft_disconnect, RemoveAppDraftConnection, alias);
    draft_command!(app_draft_summary, SetAppDraftSummary, summary);

    pub(crate) fn app_draft_connect(&mut self, call: &mut Call) -> Answer {
        let AppEntry {
            page, id: block, ..
        } = self.app_pick(call)?;
        let table = self.table_id(call)?;
        let applied = self.write_as(
            call,
            Mutation::SetAppDraftConnection {
                page,
                block,
                alias: call.required("alias")?.to_owned(),
                table,
            },
        )?;
        Ok(answer(&applied))
    }

    pub fn start_check(
        &mut self,
        actor: &Actor,
        command: &str,
        args: &Value,
    ) -> Result<Option<CheckRun>, Failure> {
        let call = Call {
            permission: &self.authority(actor)?,
            actor,
            args,
            changed: &mut Vec::new(),
        };
        match command {
            "app check" if !call.is_set("done")? => self.opening(&call).map(Some),
            "app press" => self.pressing(&call).map(Some),
            _ => Ok(None),
        }
    }

    fn opening(&mut self, call: &Call) -> Result<CheckRun, Failure> {
        let thread = thread_of(call.actor)?;
        let AppEntry { page, id, .. } = self.app_pick(call)?;
        let (copy, draft) = self.app_copy(call, page, id.clone())?;
        Ok(self.begin_check((thread, id), copy, draft))
    }

    fn pressing(&mut self, call: &Call) -> Result<CheckRun, Failure> {
        let thread = thread_of(call.actor)?;
        let block = self.app_pick(call)?.id;
        let element = call.required("element")?;
        let handler: u64 = element
            .trim_start_matches('#')
            .parse()
            .map_err(|_| usage("An element is #id, as app check lists it."))?;
        let value = call.text("value")?.map(str::to_owned);
        self.begin_press((thread, block), handler, value)
    }

    pub(crate) fn app_check(&mut self, call: &mut Call) -> Answer {
        if !call.is_set("done")? {
            let run = self.opening(call)?;
            return self.end_check(run.run());
        }
        let thread = thread_of(call.actor)?;
        let AppEntry {
            page, id: block, ..
        } = self.app_pick(call)?;
        let (session, draft) = self.checks.ready(&(thread, block.clone()))?;
        let (actions, presses) = session
            .passed()
            .map_err(|errors| Failure::new("check_failed", errors.join("\n")))?;
        let version = draft.ok_or_else(crate::app_checks::no_check)?.to_owned();
        crate::app_draft::shown_draft(self.app_doc(&block)?, &version, "check")?;
        let summary = format!("built, {actions} actions and {presses} clicks passed on test data");
        let applied = self.write_as(
            call,
            Mutation::SetAppDraftCheck {
                page,
                block,
                summary: summary.clone(),
            },
        )?;
        let mut reply = answer(&applied);
        if reply.get("proposal").is_none() {
            reply["check"] = json!(summary);
        }
        reply["note"] = json!("The check excludes changes waiting for approval.");
        Ok(reply)
    }

    fn app_copy(
        &mut self,
        call: &Call,
        page: PageId,
        block: BlockId,
    ) -> Result<(CopySource, Option<String>), Failure> {
        let app = self.app(&page, &block)?;
        let (files, bindings, version) = match self.app_draft(&block)? {
            Some(draft) => (draft.files, draft.bindings, Some(draft.content)),
            None => (app.files, app.connections, None),
        };
        let documents = self.check_fork(&page, &block, &app.entry, &files, &bindings)?;
        Ok((
            CopySource {
                documents,
                runtime: self.app_runtime()?,
                page,
                block,
                call: Self::app_call(call),
            },
            version,
        ))
    }

    pub fn app_render(&mut self, actor: &Actor, app: &str) -> Result<AppRender, Failure> {
        let call = Call {
            permission: &self.authority(actor)?,
            actor,
            args: &json!({ "app": app }),
            changed: &mut Vec::new(),
        };
        let AppEntry { page, id, .. } = self.app_pick(&call)?;
        let (copy, _) = self.app_copy(&call, page, id)?;
        let thread = thread_of(actor).unwrap_or_default();
        Ok(AppRender::new(copy, self.begin_drawing(thread)))
    }

    pub(crate) fn app_press(&mut self, call: &Call) -> Answer {
        let run = self.pressing(call)?;
        self.end_check(run.run())
    }

    pub(crate) fn app_run(&mut self, call: &mut Call) -> Answer {
        let mut lease = self.lease_called(call)?;
        let (worker, outcome) = self.run_lease(&mut lease)?;
        let run = self.finish_action(lease, Some(worker), outcome, true)?;
        call.changed.extend(run.changed());
        Ok(run.answer())
    }

    fn lease_called(&mut self, call: &Call) -> Result<AppLease, Failure> {
        let AppEntry { page, id, .. } = self.app_pick(call)?;
        let action = call.required("action")?;
        let args = call.args.get("args").cloned();
        let args = args.unwrap_or_else(|| json!({}));
        Ok(self.lease_action(&page, &id, &Self::app_call(call), action, args, None)?)
    }

    fn called<T>(
        &mut self,
        actor: &Actor,
        args: &Value,
        work: impl FnOnce(&mut Self, &Call) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        self.on_one_day(|w| {
            let reader = w.authority(actor)?;
            let call = Call {
                permission: &reader,
                actor,
                args,
                changed: &mut Vec::new(),
            };
            w.reading_as(&reader, |w| work(w, &call))
        })
    }

    pub fn lease_run(&mut self, actor: &Actor, args: &Value) -> Result<AppLease, Failure> {
        self.called(actor, args, |w, call| w.lease_called(call))
    }

    pub fn app_to_list(&mut self, actor: &Actor, args: &Value) -> Result<Option<AppLoad>, Failure> {
        self.called(actor, args, |w, call| {
            let AppEntry { page, id, .. } = w.app_pick(call)?;
            Ok(w.app_to_read(&page, &id)?)
        })
    }
}

impl ActionRun {
    pub fn changed(&self) -> Vec<Changed> {
        let applied = self.applied.iter();
        applied
            .flat_map(|applied| applied.changed.clone())
            .collect()
    }

    pub fn answer(&self) -> Value {
        let mut answer = json!({"result": self.value});
        if let Some(applied) = &self.applied {
            answer["action"] = json!(applied.action.to_string());
            if let Some(Created::Proposal(proposal)) = &applied.created {
                answer["proposal"] = json!(proposal.to_string());
            }
        }
        answer
    }
}
