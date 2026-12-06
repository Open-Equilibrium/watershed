#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, AgentProfileId, Allows, BlockId, Capability, Created, Error, Grant, MAX_CHECK_SESSIONS,
    Mutation, Origin, PageId, Permission, Request, RoleId, RoleSetup, Sensitive, Target, Template,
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

const BROKEN_APP_TS: &str = "import { app } from \"liquid:app\";\nconst x = ;\nexport default app({ tables: {}, queries: {}, actions: {} });\n";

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
        .agent_actor(thread, Some(&AgentProfileId::new("scribe")))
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

fn names(workspace: &mut Workspace, page: &PageId, block: &BlockId) -> Vec<Value> {
    let call = liquid_core::AppCall {
        actor: owner(),
        permission: Permission::Owner,
        origin: Origin::Ui,
    };
    workspace
        .run_query(page, block, &call, "names")
        .unwrap()
        .value
        .as_array()
        .unwrap()
        .clone()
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
fn app_new_makes_a_working_app_with_one_table_one_action_and_one_button() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let (page, block) = app_block(&mut workspace, &actor);
    let read = run(&mut workspace, &actor, "app read", json!({"app": "Habits"})).unwrap();
    assert_eq!(read["files"].as_object().unwrap().len(), 2);
    assert!(read["files"]["ui.tsx"].as_str().unwrap().contains("Button"));
    assert_eq!(read["declaration"]["tables"].as_array().unwrap().len(), 1);
    assert_eq!(read["declaration"]["actions"].as_array().unwrap().len(), 1);
    assert_eq!(read["versions"][0]["summary"], "First version");
    assert!(read["draft"].is_null());
    let check = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    assert_eq!(check["built"], true);
    assert!(check["errors"].as_array().unwrap().is_empty());
    assert!(text_list(&check).contains("Button \"Add item\""));
    assert!(text_list(&check).contains("Table 0 rows"));
    assert!(names(&mut workspace, &page, &block).is_empty());
}

#[test]
fn a_draft_with_a_build_error_names_the_file_and_line_and_done_refuses() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    new_app(&mut workspace, &actor);
    write(&mut workspace, &actor, "app.ts", BROKEN_APP_TS).unwrap();
    let check = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    assert_eq!(check["built"], false);
    let error = check["errors"][0].as_str().unwrap();
    assert!(error.starts_with("app.ts:2:"), "{error}");
    let refused = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits", "done": true}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "check_failed");
    assert!(refused.error.contains("app.ts:2:"));
}

#[test]
fn a_press_runs_on_test_data_in_a_copy_and_done_records_a_clean_check() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let (page, block) = app_block(&mut workspace, &actor);
    write(&mut workspace, &actor, "app.ts", APP_TS).unwrap();
    write(&mut workspace, &actor, "ui.tsx", UI_TSX).unwrap();
    let check = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    assert!(check["errors"].as_array().unwrap().is_empty());
    let pressed = run(
        &mut workspace,
        &actor,
        "app press",
        json!({"app": "Habits", "element": format!("#{}", button_id(&check))}),
    )
    .unwrap();
    assert!(text_list(&pressed).contains("Table 1 rows"), "{pressed}");
    assert!(names(&mut workspace, &page, &block).is_empty());

    run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits", "done": true}),
    )
    .unwrap();
    let read = run(&mut workspace, &actor, "app read", json!({"app": "Habits"})).unwrap();
    assert_eq!(
        read["draft"]["check"],
        "built, 1 actions and 1 clicks passed on test data"
    );
}

#[test]
fn a_draft_edit_ends_the_check_session() {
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
    write(&mut workspace, &actor, "ui.tsx", UI_TSX).unwrap();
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
fn check_sessions_are_capped_and_the_oldest_ends_first() {
    let (mut workspace, _, _) = app_workspace();
    let creator = agent(&mut workspace, THREAD);
    new_app(&mut workspace, &creator);
    let mut sessions = Vec::new();
    for index in 0..=MAX_CHECK_SESSIONS {
        let actor = agent(&mut workspace, &format!("thread-{index}"));
        let check = run(
            &mut workspace,
            &actor,
            "app check",
            json!({"app": "Habits"}),
        )
        .unwrap();
        sessions.push((actor, check));
    }
    let (oldest, oldest_check) = &sessions[0];
    let refused = run(
        &mut workspace,
        oldest,
        "app press",
        json!({"app": "Habits", "element": format!("#{}", button_id(oldest_check))}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "no_check");
    let (newest, newest_check) = sessions.last().unwrap();
    run(
        &mut workspace,
        newest,
        "app press",
        json!({"app": "Habits", "element": format!("#{}", button_id(newest_check))}),
    )
    .expect("the newest session still presses");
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

#[test]
fn run_applies_for_real_and_an_apply_grant_narrowed_to_one_action_refuses_the_others() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let (page, block) = app_block(&mut workspace, &actor);
    write(&mut workspace, &actor, "app.ts", APP_TS).unwrap();
    run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    let profile_role = role(
        &mut workspace,
        vec![Grant {
            target: Target::Workspace,
            allows: Allows {
                read: true,
                apply: true,
                ..Allows::default()
            },
        }],
    );
    let grant_role = role(
        &mut workspace,
        vec![Grant {
            target: Target::App {
                app: block.clone(),
                actions: Some(vec!["add".into()]),
            },
            allows: Allows {
                read: true,
                apply: true,
                ..Allows::default()
            },
        }],
    );
    workspace
        .apply(person(Mutation::SetAgentRole {
            agent: AgentProfileId::new("scribe"),
            role: profile_role,
        }))
        .unwrap();
    workspace
        .apply(person(Mutation::RequestAgentGrant {
            thread: "thread-narrow".into(),
            profile: AgentProfileId::new("scribe"),
        }))
        .unwrap();
    allow(&mut workspace, "thread-narrow", grant_role);
    let narrow = workspace
        .agent_actor("thread-narrow", Some(&AgentProfileId::new("scribe")))
        .unwrap();
    let applied = run(
        &mut workspace,
        &narrow,
        "app run",
        json!({"app": "Habits", "action": "add", "args": {"name": "Walk"}}),
    )
    .unwrap();
    assert!(applied["action"].is_string());
    assert_eq!(names(&mut workspace, &page, &block), [json!("Walk")]);
    let refused = run(
        &mut workspace,
        &narrow,
        "app run",
        json!({"app": "Habits", "action": "other", "args": {}}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "app");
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

#[test]
fn an_agent_never_applies_a_draft_and_a_draft_edit_is_one_action() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let (_, block) = app_block(&mut workspace, &actor);
    let page = workspace.apps().unwrap()[0].page.clone();
    let refused = workspace
        .apply(Request {
            actor: actor.clone(),
            origin: Origin::Cli,
            mutation: Mutation::ApplyAppDraft {
                page,
                block,
                number: 2,
                confirm: true,
            },
        })
        .unwrap_err();
    assert_eq!(refused, Error::NotAllowed);
    let before = workspace.history(None, 200).unwrap().len();
    write(&mut workspace, &actor, "app.ts", APP_TS).unwrap();
    assert_eq!(workspace.history(None, 200).unwrap().len(), before + 1);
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

#[test]
fn apps_lists_each_app_with_its_version_and_draft_state() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let id = new_app(&mut workspace, &actor);
    write(&mut workspace, &actor, "app.ts", APP_TS).unwrap();
    write(&mut workspace, &actor, "ui.tsx", UI_TSX).unwrap();
    let listed = run(&mut workspace, &actor, "apps", json!({})).unwrap();
    assert_eq!(
        listed,
        json!([{"id": id, "name": "Habits", "version": 1, "draft": "unchecked"}])
    );
    run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits", "done": false}),
    )
    .unwrap();
    run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits", "done": true}),
    )
    .unwrap();
    let listed = run(&mut workspace, &actor, "apps", json!({})).unwrap();
    assert_eq!(listed[0]["draft"], "checked");
}

#[test]
fn app_new_is_one_action_that_names_the_app() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let before = workspace.history(None, 200).unwrap().len();
    new_app(&mut workspace, &actor);
    assert_eq!(workspace.history(None, 200).unwrap().len(), before + 1);
    assert_eq!(workspace.apps().unwrap()[0].name, "Habits");
}

#[test]
fn a_draft_names_the_thread_that_last_wrote_it_and_a_person_write_clears_it() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let (page, block) = app_block(&mut workspace, &actor);
    write(&mut workspace, &actor, "app.ts", APP_TS).unwrap();
    let thread = |workspace: &mut Workspace| {
        workspace
            .app_summary(&page, &block)
            .unwrap()
            .draft
            .unwrap()
            .thread
    };
    assert_eq!(thread(&mut workspace), Some(THREAD.to_owned()));
    workspace
        .apply(person(Mutation::SetAppDraftFile {
            page: page.clone(),
            block: block.clone(),
            path: "ui.tsx".into(),
            text: UI_TSX.into(),
        }))
        .unwrap();
    assert_eq!(thread(&mut workspace), None);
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

#[test]
fn a_draft_connection_to_a_table_the_thread_cannot_read_is_refused() {
    let (mut workspace, area, _) = app_workspace();
    let work = common::area(&mut workspace, "Work");
    let notes = common::page(&mut workspace, &work, "Notes");
    workouts_with_two_rows(&mut workspace, &notes);
    let grant = Request {
        actor: owner(),
        origin: Origin::Ui,
        mutation: Mutation::AllowAgentGrant {
            thread: THREAD.into(),
            profile: AgentProfileId::new("scribe"),
            role: Template::CanManage.id(),
            area: Some(area),
            expires: None,
        },
    };
    workspace.apply(grant).unwrap();
    let actor = workspace
        .agent_actor(THREAD, Some(&AgentProfileId::new("scribe")))
        .unwrap();
    app_block(&mut workspace, &actor);
    write(&mut workspace, &actor, "app.ts", SESSIONS_TS).unwrap();
    let refused = run(
        &mut workspace,
        &actor,
        "app draft connect",
        json!({"app": "Habits", "alias": "workouts", "table": "Workouts"}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "not_found");
    let read = run(&mut workspace, &actor, "app read", json!({"app": "Habits"})).unwrap();
    assert!(read["draft"]["connections"].as_array().unwrap().is_empty());
}

#[test]
fn applying_the_draft_moves_its_bindings_into_use_as_one_action() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let (page, block, workouts) = connected_draft(&mut workspace, &actor);
    workspace
        .apply(person(Mutation::SetAppDraftCheck {
            page: page.clone(),
            block: block.clone(),
            summary: "Checked".into(),
        }))
        .unwrap();
    let before = workspace.history(None, 200).unwrap().len();
    workspace
        .apply(person(Mutation::ApplyAppDraft {
            page: page.clone(),
            block: block.clone(),
            number: 2,
            confirm: false,
        }))
        .unwrap();
    assert_eq!(workspace.history(None, 200).unwrap().len(), before + 1);
    let applied = workspace.app(&page, &block).unwrap();
    assert_eq!(applied.connections.get("workouts"), Some(&workouts));
    let read = run(&mut workspace, &actor, "app read", json!({"app": "Habits"})).unwrap();
    assert!(read["draft"].is_null());
    assert_eq!(read["versions"].as_array().unwrap().len(), 2);
}

#[test]
fn a_draft_binds_only_an_alias_its_app_declares_and_disconnect_drops_the_draft_binding() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let (page, block, workouts) = connected_draft(&mut workspace, &actor);
    workspace
        .apply(person(Mutation::SetAppDraftCheck {
            page: page.clone(),
            block: block.clone(),
            summary: "Checked".into(),
        }))
        .unwrap();
    workspace
        .apply(person(Mutation::ApplyAppDraft {
            page: page.clone(),
            block: block.clone(),
            number: 2,
            confirm: false,
        }))
        .unwrap();
    write(&mut workspace, &actor, "app.ts", SESSIONS_TS).unwrap();
    run(
        &mut workspace,
        &actor,
        "app draft connect",
        json!({"app": "Habits", "alias": "workouts", "table": "Workouts"}),
    )
    .unwrap();
    let undeclared = run(
        &mut workspace,
        &actor,
        "app draft connect",
        json!({"app": "Habits", "alias": "tasks", "table": "Workouts"}),
    )
    .unwrap_err();
    assert_eq!(undeclared.code, "app");
    assert!(undeclared.error.contains("tasks"), "{}", undeclared.error);
    run(
        &mut workspace,
        &actor,
        "app draft disconnect",
        json!({"app": "Habits", "alias": "workouts"}),
    )
    .unwrap();
    let read = run(&mut workspace, &actor, "app read", json!({"app": "Habits"})).unwrap();
    assert_eq!(
        read["draft"]["connections"],
        json!([{"alias": "workouts", "table": null}])
    );
    let applied = workspace.app(&page, &block).unwrap();
    assert_eq!(applied.connections.get("workouts"), Some(&workouts));
    assert_eq!(table_of(&mut workspace, "Workouts"), workouts);
}

fn table_of(workspace: &mut Workspace, name: &str) -> BlockId {
    let doc = workspace.tables().unwrap();
    doc.into_iter()
        .find(|entry| entry.name == name)
        .map(|entry| entry.id)
        .unwrap()
}

#[test]
fn a_draft_connection_at_the_workspace_boundary_needs_read_on_its_table() {
    let (mut workspace, area, _) = app_workspace();
    let work = common::area(&mut workspace, "Work");
    let notes = common::page(&mut workspace, &work, "Notes");
    let workouts = workouts_with_two_rows(&mut workspace, &notes);
    workspace
        .apply(Request {
            actor: owner(),
            origin: Origin::Ui,
            mutation: Mutation::AllowAgentGrant {
                thread: THREAD.into(),
                profile: AgentProfileId::new("scribe"),
                role: Template::CanManage.id(),
                area: Some(area),
                expires: None,
            },
        })
        .unwrap();
    let actor = workspace
        .agent_actor(THREAD, Some(&AgentProfileId::new("scribe")))
        .unwrap();
    let (page, block) = app_block(&mut workspace, &actor);
    write(&mut workspace, &actor, "app.ts", SESSIONS_TS).unwrap();
    let connect = workspace.apply(Request {
        actor: actor.clone(),
        origin: Origin::Ui,
        mutation: Mutation::SetAppDraftConnection {
            page: page.clone(),
            block: block.clone(),
            alias: "workouts".into(),
            table: workouts,
        },
    });
    assert_eq!(
        connect.unwrap_err(),
        Error::Denied {
            capability: Capability::Read,
            table: String::new(),
        }
    );
    let draft = workspace.app_summary(&page, &block).unwrap().draft.unwrap();
    assert!(draft.connections.is_empty());
}

const BROKEN_REFRESH_UI: &str = r#"import { Button, Stack, Table, useAction, useQuery } from "liquid:app";

export default function Items() {
  const names = useQuery("names") ?? [];
  const add = useAction("add");
  return (
    <Stack>
      <Button label="Add item" onPress={() => add({ name: "New item" })} />
      <Table columns={["Name"]} rows={names.map((name) => [name.missing.value])} />
    </Stack>
  );
}
"#;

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
fn a_press_whose_refreshed_view_fails_to_render_fails_the_check() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    new_app(&mut workspace, &actor);
    write(&mut workspace, &actor, "app.ts", APP_TS).unwrap();
    write(&mut workspace, &actor, "ui.tsx", BROKEN_REFRESH_UI).unwrap();
    let check = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    assert!(check["errors"].as_array().unwrap().is_empty());
    let pressed = run(
        &mut workspace,
        &actor,
        "app press",
        json!({"app": "Habits", "element": format!("#{}", button_id(&check))}),
    )
    .unwrap();
    assert!(
        !pressed["errors"].as_array().unwrap().is_empty(),
        "{pressed}"
    );
    let refused = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits", "done": true}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "check_failed");
}

#[test]
fn a_live_binding_change_clears_the_saved_check_and_ends_an_open_one() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let (page, block, _) = connected_draft(&mut workspace, &actor);
    workspace
        .apply(person(Mutation::SetAppDraftCheck {
            page: page.clone(),
            block: block.clone(),
            summary: "Checked".into(),
        }))
        .unwrap();
    workspace
        .apply(person(Mutation::ApplyAppDraft {
            page: page.clone(),
            block: block.clone(),
            number: 2,
            confirm: false,
        }))
        .unwrap();
    write(&mut workspace, &actor, "ui.tsx", SESSIONS_UI).unwrap();
    run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits", "done": true}),
    )
    .unwrap();
    let (other, _) = table(&mut workspace, &page, "Other");
    workspace
        .apply(person(Mutation::BindAppConnection {
            page: page.clone(),
            block: block.clone(),
            alias: "workouts".into(),
            table: other,
        }))
        .unwrap();
    let read = run(&mut workspace, &actor, "app read", json!({"app": "Habits"})).unwrap();
    assert!(read["draft"]["check"].is_null(), "{read}");

    run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    workspace
        .apply(person(Mutation::UnbindAppConnection {
            page,
            block,
            alias: "workouts".into(),
        }))
        .unwrap();
    let refused = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits", "done": true}),
    )
    .unwrap_err();
    assert_eq!(refused.code, "no_check");
}

#[test]
fn a_check_runs_a_draft_that_declares_a_new_table_against_that_schema() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    new_app(&mut workspace, &actor);
    write(&mut workspace, &actor, "app.ts", NOTES_TS).unwrap();
    write(&mut workspace, &actor, "ui.tsx", NOTES_UI).unwrap();
    let check = run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits"}),
    )
    .unwrap();
    assert!(check["errors"].as_array().unwrap().is_empty(), "{check}");
    run(
        &mut workspace,
        &actor,
        "app check",
        json!({"app": "Habits", "done": true}),
    )
    .unwrap();
    let live: Vec<String> = workspace
        .tables()
        .unwrap()
        .into_iter()
        .map(|table| table.name)
        .collect();
    assert!(!live.iter().any(|name| name == "Notes"), "{live:?}");
}

#[test]
fn restoring_a_version_restores_the_bindings_it_recorded() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let (page, block, workouts) = connected_draft(&mut workspace, &actor);
    workspace
        .apply(person(Mutation::SetAppDraftCheck {
            page: page.clone(),
            block: block.clone(),
            summary: "Checked".into(),
        }))
        .unwrap();
    workspace
        .apply(person(Mutation::ApplyAppDraft {
            page: page.clone(),
            block: block.clone(),
            number: 2,
            confirm: false,
        }))
        .unwrap();
    let (other, _) = table(&mut workspace, &page, "Other");
    workspace
        .apply(person(Mutation::SetAppDraftConnection {
            page: page.clone(),
            block: block.clone(),
            alias: "workouts".into(),
            table: other.clone(),
        }))
        .unwrap();
    workspace
        .apply(person(Mutation::SetAppDraftCheck {
            page: page.clone(),
            block: block.clone(),
            summary: "Checked".into(),
        }))
        .unwrap();
    workspace
        .apply(person(Mutation::ApplyAppDraft {
            page: page.clone(),
            block: block.clone(),
            number: 3,
            confirm: false,
        }))
        .unwrap();
    assert_eq!(
        workspace
            .app(&page, &block)
            .unwrap()
            .connections
            .get("workouts"),
        Some(&other)
    );
    workspace
        .apply(person(Mutation::RestoreAppVersion {
            page: page.clone(),
            block: block.clone(),
            number: 2,
            confirm: false,
        }))
        .unwrap();
    assert_eq!(
        workspace
            .app(&page, &block)
            .unwrap()
            .connections
            .get("workouts"),
        Some(&workouts)
    );
}

#[test]
fn a_draft_and_a_version_keep_the_actor_that_wrote_them() {
    let (mut workspace, _, _) = app_workspace();
    let actor = agent(&mut workspace, THREAD);
    let (page, block) = app_block(&mut workspace, &actor);
    write(&mut workspace, &actor, "app.ts", APP_TS).unwrap();
    let summary = workspace.app_summary(&page, &block).unwrap();
    assert_eq!(summary.draft.unwrap().author, Some(actor.clone()));
    assert_eq!(summary.versions[0].author, Some(actor));
}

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
