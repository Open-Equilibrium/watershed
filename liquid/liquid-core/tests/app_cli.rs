#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, AgentProfileId, Allows, BlockId, Created, Grant, Mutation, Origin, PageId, Request,
    RoleId, RoleSetup, Sensitive, Target, Template,
};
use serde_json::{Value, json};

const APP_TS: &str = r#"import { action, app, query, table, text } from "liquid:app";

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
    other: action({ description: "Do nothing", args: {} }, () => 0),
  },
});
"#;

const UI_TSX: &str = r#"import { Button, Heading, Stack, Table, useAction, useQuery } from "liquid:app";

export default function Items() {
  const names = useQuery("names") ?? [];
  const add = useAction("add");
  return (
    <Stack>
      <Heading>Items</Heading>
      <Button label="Add item" onPress={() => add({ name: "New item" })} />
      <Table columns={["Name"]} rows={names.map((name) => [name])} />
    </Stack>
  );
}
"#;

const THREAD: &str = "thread-app";

fn person(mutation: Mutation) -> Request {
    Request {
        actor: owner(),
        origin: Origin::Ui,
        mutation,
    }
}

fn allow(workspace: &mut Workspace, thread: &str, role: RoleId) {
    workspace
        .apply(person(Mutation::AllowAgentGrant {
            thread: thread.into(),
            profile: AgentProfileId::new("scribe"),
            role,
            area: None,
            expires: None,
        }))
        .unwrap();
}

fn agent(workspace: &mut Workspace, thread: &str) -> Actor {
    allow(workspace, thread, Template::CanManage.id());
    workspace
        .agent_actor(
            thread,
            Some(&AgentProfileId::new("scribe")),
            &mut Vec::new(),
        )
        .unwrap()
}

fn run(
    workspace: &mut Workspace,
    actor: &Actor,
    command: &str,
    args: Value,
) -> Result<Value, Failure> {
    workspace
        .cli(actor.clone(), command, args)
        .map(|(value, _)| value)
}

fn new_app(workspace: &mut Workspace, actor: &Actor) -> String {
    run(
        workspace,
        actor,
        "app new",
        json!({"page": "Habits", "name": "Habits"}),
    )
    .unwrap()["app"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn write(
    workspace: &mut Workspace,
    actor: &Actor,
    path: &str,
    text: &str,
) -> Result<Value, Failure> {
    run(
        workspace,
        actor,
        "app draft write",
        json!({"app": "Habits", "path": path, "text": text}),
    )
}

fn app_block(workspace: &mut Workspace, actor: &Actor) -> (PageId, BlockId) {
    let id = new_app(workspace, actor);
    let block = BlockId::parse(&id).unwrap();
    let page = workspace.apps().unwrap()[0].page.clone();
    (page, block)
}

fn text_list(check: &Value) -> String {
    check["ui"].as_str().unwrap().to_owned()
}

fn button_id(check: &Value) -> u64 {
    text_list(check)
        .lines()
        .find(|line| line.contains("Button"))
        .and_then(|line| line.trim_start().strip_prefix('#'))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|id| id.parse().ok())
        .unwrap()
}

#[test]
fn a_check_session_ends_when_its_thread_grant_is_revoked() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    new_app(&mut workspace, &actor);
    let check = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    workspace
        .apply(person(Mutation::RevokeAgentGrant {
            thread: THREAD.into(),
        }))
        .unwrap();
    allow(&mut workspace, THREAD, Template::CanManage.id());
    let refused = run(
        &mut workspace,
        &actor,
        "app press",
        json!({"app": "Habits", "element": format!("#{}", button_id(&check))}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "no_check");
}

#[test]
fn a_check_session_ends_when_its_thread_grant_is_allowed_with_a_narrower_role() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    new_app(&mut workspace, &actor);
    let check = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    allow(&mut workspace, THREAD, Template::CanView.id());
    let press = json!({"app": "Habits", "element": format!("#{}", button_id(&check))});
    let refused = run(&mut workspace, &actor, "app press", press.clone()).unwrap_err();
    assert_eq!(refused.code, "no_check");
    allow(&mut workspace, THREAD, Template::CanManage.id());
    let refused = run(&mut workspace, &actor, "app press", press).unwrap_err();
    assert_eq!(refused.code, "no_check");
}

#[test]
fn done_refuses_after_a_runtime_error_in_the_check_and_records_no_check() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    new_app(&mut workspace, &actor);
    let failing = APP_TS.replace(
        "    other: action({ description: \"Do nothing\", args: {} }, () => 0),",
        "    other: action({ description: \"Fail\", args: {} }, () => { throw new Error(\"boom\"); }),",
    );
    let failing_ui = UI_TSX
        .replace("useAction(\"add\")", "useAction(\"other\")")
        .replace("add({ name: \"New item\" })", "add({})");
    write(&mut workspace, &actor, "app.ts", &failing).unwrap();
    write(&mut workspace, &actor, "ui.tsx", &failing_ui).unwrap();
    let check = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    let pressed = run(
        &mut workspace,
        &actor,
        "app press",
        json!({"app": "Habits", "element": format!("#{}", button_id(&check))}),
    )
    .unwrap();
    assert!(pressed["errors"][0].as_str().unwrap().contains("boom"));
    let refused = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits", "done": true}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "check_failed");
    let read = run(&mut workspace, &actor, "app read", json!({"app": "Habits"})).unwrap();
    assert!(read["draft"]["check"].is_null());
}

fn role(workspace: &mut Workspace, grants: Vec<Grant>) -> RoleId {
    let setup = RoleSetup {
        name: "Narrow".into(),
        grants,
        sensitive: Sensitive::ALL.into(),
    };
    let Created::Role(role) = created(workspace, Mutation::CreateRole { setup }) else {
        panic!("a Role")
    };
    role
}

fn grant(target: Target, allows: Allows) -> Grant {
    Grant { target, allows }
}

fn set_agent_role(workspace: &mut Workspace, grants: Vec<Grant>) {
    let reader = role(workspace, grants);
    workspace
        .apply(person(Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role: reader,
        }))
        .unwrap();
}

#[test]
fn a_draft_write_needs_propose_or_apply_on_the_app_area_or_a_page_naming_the_app() {
    let (mut workspace, area, page) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let app = BlockId::parse(&new_app(&mut workspace, &actor)).unwrap();
    let reads = Allows {
        read: true,
        ..Allows::default()
    };
    let cases = [
        (vec![grant(Target::Area(area.clone()), reads)], None),
        (
            vec![
                grant(Target::Area(area.clone()), reads),
                grant(
                    Target::App {
                        app: app.clone(),
                        actions: None,
                    },
                    Allows {
                        apply: true,
                        ..Allows::default()
                    },
                ),
            ],
            None,
        ),
        (
            vec![grant(
                Target::Area(area.clone()),
                Allows {
                    propose: true,
                    ..reads
                },
            )],
            Some("proposal"),
        ),
        (
            vec![
                grant(Target::Area(area.clone()), reads),
                grant(
                    Target::Page(page.clone()),
                    Allows {
                        apply: true,
                        ..Allows::default()
                    },
                ),
            ],
            Some("action"),
        ),
    ];
    for (grants, outcome) in cases {
        set_agent_role(&mut workspace, grants);
        let written = write(&mut workspace, &actor, "app.ts", APP_TS);
        match outcome {
            Some(key) => assert!(written.unwrap().get(key).is_some()),
            None => assert_eq!(written.unwrap_err().code, "app"),
        }
    }
}

const SESSIONS_TS: &str = r#"import { app, connection, query } from "liquid:app";

export default app({
  connections: { workouts: connection() },
  queries: {
    count: query((db) => db.table("workouts").list().length),
  },
  actions: {},
});
"#;

const SESSIONS_UI: &str = r#"import { Stack, Text, useQuery } from "liquid:app";

export default function Sessions() {
  const count = useQuery("count", {}) ?? 0;
  return (
    <Stack>
      <Text>{`${count} sessions`}</Text>
    </Stack>
  );
}
"#;

fn workouts_with_two_rows(workspace: &mut Workspace, page: &PageId) -> BlockId {
    let (workouts, _) = table(workspace, page, "Workouts");
    row(workspace, &workouts);
    row(workspace, &workouts);
    workouts
}

fn connected_draft(workspace: &mut Workspace, actor: &Actor) -> (PageId, BlockId, BlockId) {
    let (page, block) = app_block(workspace, actor);
    let workouts = workouts_with_two_rows(workspace, &page);
    write(workspace, actor, "app.ts", SESSIONS_TS).unwrap();
    write(workspace, actor, "ui.tsx", SESSIONS_UI).unwrap();
    run(
        workspace,
        actor,
        "app draft connect",
        json!({"app": "Habits", "alias": "workouts", "table": "Workouts"}),
    )
    .unwrap();
    (page, block, workouts)
}

#[test]
fn an_agent_binds_its_draft_to_a_table_it_reads_and_the_check_reads_those_rows() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    connected_draft(&mut workspace, &actor);
    let read = run(&mut workspace, &actor, "app read", json!({"app": "Habits"})).unwrap();
    assert_eq!(
        read["draft"]["connections"],
        json!([{"alias": "workouts", "table": "Workouts"}])
    );
    let check = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    assert!(check["errors"].as_array().unwrap().is_empty(), "{check}");
    assert!(text_list(&check).contains("2 sessions"), "{check}");
}

const NOTES_TS: &str = r#"import { app, query, table, text } from "liquid:app";

const notes = table("Notes", { body: text() });

export default app({
  tables: { notes },
  queries: {
    bodies: query((db) => db.table(notes).list().map((row) => row.fields.body)),
  },
  actions: {},
});
"#;

const NOTES_UI: &str = r#"import { Stack, Table, useQuery } from "liquid:app";

export default function Notes() {
  const bodies = useQuery("bodies") ?? [];
  return (
    <Stack>
      <Table columns={["Body"]} rows={bodies.map((body) => [body])} />
    </Stack>
  );
}
"#;

#[test]
fn the_tables_a_draft_would_drop_are_data_the_caller_reads_before_apply() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let (page, block) = app_block(&mut workspace, &actor);
    let items = workspace
        .tables()
        .unwrap()
        .into_iter()
        .find(|table| table.name == "Items")
        .unwrap()
        .id;
    row(&mut workspace, &items);
    write(&mut workspace, &actor, "app.ts", NOTES_TS).unwrap();
    write(&mut workspace, &actor, "ui.tsx", NOTES_UI).unwrap();
    assert_eq!(
        workspace.app_drops(&page, &block, None).unwrap(),
        ["the Table Items with its rows"]
    );
}

#[test]
fn a_new_or_read_app_names_the_reference_a_reply_shows_it_by() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let made = run(
        &mut workspace,
        &actor,
        "app new",
        json!({"page": "Habits", "name": "Habits"}),
    )
    .unwrap();
    let page = workspace.apps().unwrap()[0].page.clone();
    let reference = format!("liquid://page/{page}/{}", made["app"].as_str().unwrap());

    assert_eq!(made["ref"], json!(reference));
    let read = run(&mut workspace, &actor, "app read", json!({"app": "Habits"})).unwrap();
    assert_eq!(read["ref"], json!(reference));
}
