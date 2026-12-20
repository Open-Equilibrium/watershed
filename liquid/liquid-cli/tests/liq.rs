#![allow(clippy::unwrap_used)]

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use liquid_bridge::harness::Host;
use liquid_core::{
    AgentProfileId, AreaId, BlockId, Created, FieldKind, Mutation, Place, Repository, RowId,
    Template,
};
use serde_json::Value;

const THREAD: &str = "thread-liq";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = PathBuf::from("/tmp").join(format!("liq-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn liq(home: &Path, thread: Option<&str>, args: &[&str]) -> (bool, Value) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_liq"));
    command.env("HOME", home).args(args);
    match thread {
        Some(thread) => command.env("T3CODE_THREAD_ID", thread),
        None => command.env_remove("T3CODE_THREAD_ID"),
    };
    let output = command.output().unwrap();
    let value = serde_json::from_slice(&output.stdout).unwrap();
    (output.status.success(), value)
}

fn ok(home: &Path, args: &[&str]) -> Value {
    let (success, value) = liq(home, Some(THREAD), args);
    assert!(success, "liq {args:?} failed: {value}");
    value["result"].clone()
}

fn refused(home: &Path, args: &[&str]) -> Value {
    let (success, value) = liq(home, Some(THREAD), args);
    assert!(!success, "liq {args:?} should fail: {value}");
    value["error"].clone()
}

fn created(host: &Host, mutation: Mutation) -> Created {
    host.apply(mutation).unwrap().created.unwrap()
}

fn expenses(host: &Host, area: &AreaId) -> BlockId {
    let Created::Table(table) = created(
        host,
        Mutation::CreateTable {
            id: None,
            area: area.clone(),
            name: "Expenses".into(),
        },
    ) else {
        panic!("a Table")
    };
    table
}

#[test]
fn liq_refuses_without_a_thread_and_says_when_liquid_is_not_running() {
    let folder = Folder::new("refusals");
    let (success, value) = liq(&folder.0, None, &["status"]);
    assert!(!success);
    assert_eq!(value["error"]["code"], "no_thread");
    let (success, value) = liq(&folder.0, Some(THREAD), &["status"]);
    assert!(!success);
    assert_eq!(value["error"]["code"], "not_running");
}

#[test]
fn a_thread_without_a_grant_is_asked_once_and_then_works_through_the_channel() {
    let folder = Folder::new("grants");
    let home = folder.0.join("home");
    let host = Host::open(&home, &folder.0.join("replica")).unwrap();
    let Created::Area(area) = created(
        &host,
        Mutation::CreateArea {
            id: None,
            name: "Private".into(),
        },
    ) else {
        panic!("an Area")
    };
    let table = expenses(&host, &area);
    created(
        &host,
        Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: "Amount".into(),
            kind: FieldKind::Number,
        },
    );
    host.remember(THREAD, "scribe");

    assert_eq!(refused(&home, &["status"])["code"], "no_grant");

    host.apply(Mutation::AllowAgentGrant {
        thread: THREAD.into(),
        profile: AgentProfileId::new("scribe"),
        role: Template::CanEdit.id(),
        area: Some(area),
        expires: None,
    })
    .unwrap();
    assert_eq!(ok(&home, &["status"])["agent"], "scribe");

    for amount_text in ["12", "40"] {
        let field = format!("Amount={amount_text}");
        let added = ok(&home, &["row", "add", "Expenses", "--set", &field]);
        assert!(added["row"].is_string());
    }
    let filtered = ok(
        &home,
        &["table", "rows", "Expenses", "--where", "Amount=12"],
    );
    assert_eq!(filtered["count"], 1);
    assert_eq!(filtered["rows"][0]["cells"]["Amount"], 12.0);

    let first = ok(&home, &["table", "rows", "Expenses", "--limit", "1"]);
    let cursor = first["cursor"].as_str().unwrap().to_owned();
    let second = ok(
        &home,
        &[
            "table", "rows", "Expenses", "--limit", "1", "--cursor", &cursor,
        ],
    );
    assert_ne!(first["rows"][0]["id"], second["rows"][0]["id"]);

    let history = ok(&home, &["history", "--mine", "--limit", "5"]);
    assert_eq!(history[0]["origin"], "cli");
    assert!(
        history[0]["actor"]
            .as_str()
            .unwrap()
            .starts_with("scribe for ")
    );

    let row: RowId = RowId::parse(first["rows"][0]["id"].as_str().unwrap()).unwrap();
    let proposed = ok(&home, &["row", "rm", "Expenses", &row.to_string()]);
    let proposal = proposed["proposal"].as_str().unwrap().to_owned();
    let listed = ok(&home, &["proposals"]);
    assert_eq!(listed[0]["id"], proposal);

    host.apply(Mutation::RevokeAgentGrant {
        thread: THREAD.into(),
    })
    .unwrap();
    assert_eq!(refused(&home, &["status"])["code"], "no_grant");
}

#[test]
fn pages_and_imports_go_through_the_channel_and_an_ambiguous_name_lists_its_candidates() {
    let folder = Folder::new("pages");
    let home = folder.0.join("home");
    let host = Host::open(&home, &folder.0.join("replica")).unwrap();
    let Created::Area(area) = created(
        &host,
        Mutation::CreateArea {
            id: None,
            name: "Private".into(),
        },
    ) else {
        panic!("an Area")
    };
    let Created::Page(budget) = created(
        &host,
        Mutation::CreatePage {
            id: None,
            area: area.clone(),
            parent: None,
            title: "Budget".into(),
        },
    ) else {
        panic!("a Page")
    };
    host.apply(Mutation::CreatePage {
        id: None,
        area: area.clone(),
        parent: None,
        title: "Budget".into(),
    })
    .unwrap();
    host.apply(Mutation::CreateArea {
        id: None,
        name: "Work".into(),
    })
    .unwrap();
    expenses(&host, &area);
    host.remember(THREAD, "scribe");
    host.apply(Mutation::AllowAgentGrant {
        thread: THREAD.into(),
        profile: AgentProfileId::new("scribe"),
        role: Template::CanEdit.id(),
        area: None,
        expires: None,
    })
    .unwrap();

    let ambiguous = refused(&home, &["page", "read", "Budget"]);
    assert_eq!(ambiguous["code"], "ambiguous");
    assert!(
        ambiguous["error"]
            .as_str()
            .unwrap()
            .contains(&budget.to_string())
    );

    let trip = folder.0.join("import");
    std::fs::create_dir_all(&trip).unwrap();
    std::fs::write(trip.join("Trip.md"), "# Trip\n\nLisbon.\n").unwrap();
    let imported = ok(
        &home,
        &[
            "page",
            "import",
            trip.to_str().unwrap(),
            "--under",
            &budget.to_string(),
        ],
    );
    assert!(imported["page"].is_string());
    let listed = ok(&home, &["pages"]);
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .any(|page| page["title"] == "Trip")
    );

    let created_page = ok(
        &home,
        &["page", "new", "Plans", "--under", &budget.to_string()],
    );
    assert!(created_page["page"].is_string());
    let read = ok(&home, &["page", "read", &budget.to_string()]);
    assert!(read["markdown"].is_string());
    assert!(
        ok(&home, &["tables"])
            .as_array()
            .unwrap()
            .iter()
            .any(|table| table["name"] == "Expenses")
    );
    assert!(!ok(&home, &["history"]).as_array().unwrap().is_empty());
    assert_eq!(refused(&home, &["frobnicate"])["code"], "usage");
}

fn ok_with_input(home: &Path, args: &[&str], input: &str) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_liq"))
        .env("HOME", home)
        .env("T3CODE_THREAD_ID", THREAD)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(output.status.success(), "liq {args:?} failed: {value}");
    value["result"].clone()
}

const BROKEN_APP_TS: &str = "import { app } from \"liquid:app\";\nconst x = ;\nexport default app({ tables: {}, queries: {}, actions: {} });\n";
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

fn workspace_with_page(folder: &Folder) -> (PathBuf, Host, AreaId) {
    let home = folder.0.join("home");
    let host = Host::open(&home, &folder.0.join("replica")).unwrap();
    let Created::Area(area) = created(
        &host,
        Mutation::CreateArea {
            id: None,
            name: "Private".into(),
        },
    ) else {
        panic!("an Area")
    };
    created(
        &host,
        Mutation::CreatePage {
            id: None,
            area: area.clone(),
            parent: None,
            title: "Habits".into(),
        },
    );
    host.remember(THREAD, "scribe");
    host.apply(Mutation::AllowAgentGrant {
        thread: THREAD.into(),
        profile: AgentProfileId::new("scribe"),
        role: Template::CanEdit.id(),
        area: None,
        expires: None,
    })
    .unwrap();
    (home, host, area)
}

#[test]
fn an_app_is_built_checked_pressed_and_marked_done_through_liq() {
    let folder = Folder::new("apps");
    let (home, _host, _) = workspace_with_page(&folder);
    let made = ok(&home, &["app", "new", "Habits", "Habit list"]);
    assert!(made["app"].is_string());
    let listed = ok(&home, &["apps"]);
    assert_eq!(listed[0]["name"], "Habit list");
    assert_eq!(listed[0]["draft"], "none");

    let broken = folder.0.join("broken.ts");
    std::fs::write(&broken, BROKEN_APP_TS).unwrap();
    ok(
        &home,
        &[
            "app",
            "draft",
            "write",
            "Habit list",
            "app.ts",
            "--file",
            broken.to_str().unwrap(),
        ],
    );
    let failed = ok(&home, &["app", "check", "Habit list"]);
    assert_eq!(failed["built"], false);
    assert!(
        failed["errors"][0]
            .as_str()
            .unwrap()
            .starts_with("app.ts:2:")
    );

    let fixed = folder.0.join("app.ts");
    std::fs::write(&fixed, APP_TS).unwrap();
    ok(
        &home,
        &[
            "app",
            "draft",
            "write",
            "Habit list",
            "app.ts",
            "--file",
            fixed.to_str().unwrap(),
        ],
    );
    ok_with_input(
        &home,
        &["app", "draft", "write", "Habit list", "ui.tsx"],
        UI_TSX,
    );
    let built = ok(&home, &["app", "check", "Habit list"]);
    assert_eq!(built["built"], true);
    let button = built["ui"]
        .as_str()
        .unwrap()
        .lines()
        .find(|line| line.contains("Button"))
        .and_then(|line| line.trim_start().strip_prefix('#'))
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap()
        .to_owned();
    let pressed = ok(
        &home,
        &["app", "press", "Habit list", &format!("#{button}")],
    );
    assert!(pressed["ui"].as_str().unwrap().contains("Table 1 rows"));

    ok(&home, &["app", "check", "Habit list", "--done"]);
    let read = ok(&home, &["app", "read", "Habit list"]);
    assert_eq!(
        read["draft"]["check"],
        "built, 1 actions and 1 clicks passed on test data"
    );
    let run = ok(
        &home,
        &[
            "app",
            "run",
            "Habit list",
            "add",
            "--args",
            r#"{"name":"Walk"}"#,
        ],
    );
    assert!(run["action"].is_string());
}

#[test]
fn table_read_returns_the_fields_and_the_views_of_a_table_through_the_channel() {
    let folder = Folder::new("table-read");
    let (home, host, area) = workspace_with_page(&folder);
    let table = expenses(&host, &area);
    host.apply(Mutation::AddField {
        block: table,
        place: Place::Last,
        name: "Amount".into(),
        kind: FieldKind::Number,
    })
    .unwrap();
    let read = ok(&home, &["table", "read", "Expenses"]);
    assert_eq!(read["name"], "Expenses");
    let fields = read["fields"].as_array().unwrap();
    assert!(
        fields
            .iter()
            .any(|field| field["name"] == "Amount" && field["kind"] == "number")
    );
}

#[test]
fn help_for_agents_prints_the_reference_without_a_thread() {
    let folder = Folder::new("help");
    let output = Command::new(env!("CARGO_BIN_EXE_liq"))
        .env("HOME", &folder.0)
        .env_remove("T3CODE_THREAD_ID")
        .args(["help", "--agent"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("liq app check <app> [--done]"));
    assert!(text.contains(&liquid_channel::app_limits_table()));
}

#[test]
fn liq_reports_channel_off_with_the_reason_liquid_recorded() {
    let folder = Folder::new("channel-off");
    let home = folder.0.join("home");
    let socket = liquid_channel::socket_path_in(&home);
    std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
    std::fs::write(
        liquid_channel::off_path(&socket),
        "the channel folder is not writable",
    )
    .unwrap();
    let error = refused(&home, &["status"]);
    assert_eq!(error["code"], "channel_off");
    assert_eq!(error["error"], "the channel folder is not writable");
}

#[test]
fn extra_words_are_refused_as_usage_before_anything_is_sent() {
    let folder = Folder::new("extra-words");
    for args in [
        &["status", "now"][..],
        &["row", "rm", "Expenses", "r1", "r2"],
        &["row", "rm", "Expenses", "r1", "--set", "Amount=1"],
        &["history", "everything"],
    ] {
        let error = refused(&folder.0, args);
        assert_eq!(error["code"], "usage", "{args:?}");
        let message = error["error"].as_str().unwrap();
        assert!(!message.contains("no command"), "{args:?}: {message}");
    }
}

#[test]
fn help_without_a_known_topic_is_a_usage_error_that_lists_the_topics() {
    let folder = Folder::new("help-usage");
    for args in [&["help"][..], &["help", "everything"]] {
        let (success, value) = liq(&folder.0, Some(THREAD), args);
        assert!(!success, "{args:?}");
        assert_eq!(value["error"]["code"], "usage", "{args:?}");
        let message = value["error"]["error"].as_str().unwrap();
        assert!(message.contains("workspace, tables, apps"), "{message}");
    }
}

#[test]
fn a_socket_the_sandbox_denies_is_not_reported_as_liquid_not_running() {
    let folder = Folder::new("sandboxed");
    let home = folder.0.join("home");
    let socket = liquid_channel::socket_path_in(&home);
    let dir = socket.parent().unwrap();
    std::fs::create_dir_all(dir).unwrap();
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o000)).unwrap();
    let error = refused(&home, &["status"]);
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(error["code"], "permission_denied");
}

#[test]
fn table_rows_pages_by_cursor_and_refuses_a_zero_limit() {
    let folder = Folder::new("paging");
    let (home, host, area) = workspace_with_page(&folder);
    let table = expenses(&host, &area);
    for _ in 0..3 {
        host.apply(Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        })
        .unwrap();
    }
    let first = ok(&home, &["table", "rows", "Expenses", "--limit", "2"]);
    assert_eq!(first["rows"].as_array().unwrap().len(), 2);
    assert_eq!(first["cursor"], "2");
    let second = ok(
        &home,
        &["table", "rows", "Expenses", "--limit", "2", "--cursor", "2"],
    );
    let rest = second["rows"].as_array().unwrap();
    assert_eq!(rest.len(), 1);
    assert!(second["cursor"].is_null());
    assert!(
        first["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"] != rest[0]["id"])
    );
    assert_eq!(
        refused(&home, &["table", "rows", "Expenses", "--limit", "0"])["code"],
        "usage"
    );
}

#[test]
fn a_limit_failure_names_the_limit_its_value_and_the_command() {
    let folder = Folder::new("limits");
    let (home, _host, _area) = workspace_with_page(&folder);
    let created = ok(&home, &["app", "new", "Habits", "Tracker"]);
    let app = created["app"].as_str().unwrap().to_owned();
    let summary = "x".repeat(201);
    let error = refused(&home, &["app", "draft", "summary", &app, &summary]);
    assert_eq!(error["code"], "limit");
    assert_eq!(error["limit"], 200);
    assert_eq!(error["command"], "app draft summary");
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("MAX_SUMMARY_BYTES"),
        "{error}"
    );
}

#[test]
fn a_request_over_the_channel_cap_is_refused_at_once_and_names_the_cap() {
    let folder = Folder::new("oversize");
    let (home, _host, _area) = workspace_with_page(&folder);
    let created = ok(&home, &["app", "new", "Habits", "Tracker"]);
    let app = created["app"].as_str().unwrap().to_owned();
    let big = folder.0.join("big.ts");
    std::fs::write(&big, "x".repeat(300 * 1024)).unwrap();
    let error = refused(
        &home,
        &[
            "app",
            "draft",
            "write",
            &app,
            "big.ts",
            "--file",
            big.to_str().unwrap(),
        ],
    );
    assert_eq!(error["code"], "too_large");
    assert_eq!(error["limit"], 256 * 1024);
}

fn liq_within(
    cwd: &Path,
    home: &Path,
    args: &[&str],
    limit: std::time::Duration,
) -> Option<(bool, Value)> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_liq"))
        .current_dir(cwd)
        .env("HOME", home)
        .env("T3CODE_THREAD_ID", THREAD)
        .args(args)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let started = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            let mut out = String::new();
            child
                .stdout
                .take()
                .unwrap()
                .read_to_string(&mut out)
                .unwrap();
            return Some((status.success(), serde_json::from_str(&out).unwrap()));
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn a_named_pipe_is_refused_before_anything_is_read_or_sent() {
    let folder = Folder::new("fifo-import");
    let trip = folder.0.join("import");
    std::fs::create_dir_all(&trip).unwrap();
    let pipe = trip.join("Pipe.md");
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let (success, value) = liq_within(
        &folder.0,
        &folder.0,
        &["page", "import", pipe.to_str().unwrap()],
        std::time::Duration::from_secs(5),
    )
    .expect("liq does not block on a named pipe");
    assert!(!success);
    assert_eq!(value["error"]["code"], "usage");
    let (_, value) = liq_within(
        &folder.0,
        &folder.0,
        &["page", "import", trip.to_str().unwrap()],
        std::time::Duration::from_secs(5),
    )
    .expect("liq does not block on a folder with a named pipe");
    assert_eq!(value["error"]["code"], "usage");
}

#[test]
fn direct_paths_count_against_the_markdown_file_cap_and_the_error_names_it() {
    let folder = Folder::new("import-cap");
    let many = folder.0.join("many");
    std::fs::create_dir_all(&many).unwrap();
    let mut names = Vec::new();
    for index in 0..=liquid_channel::MAX_IMPORT_FILES {
        let name = format!("n{index}.md");
        std::fs::write(many.join(&name), "# n\n").unwrap();
        names.push(name);
    }
    let mut args = vec!["page", "import"];
    args.extend(names.iter().map(String::as_str));
    let (success, value) = liq_within(&many, &folder.0, &args, std::time::Duration::from_secs(60))
        .expect("liq finishes the count");
    assert!(!success);
    assert_eq!(value["error"]["code"], "limit");
    assert_eq!(value["error"]["limit"], liquid_channel::MAX_IMPORT_FILES);
    assert_eq!(value["error"]["command"], "page import");
    assert!(
        value["error"]["error"]
            .as_str()
            .unwrap()
            .contains("MAX_IMPORT_FILES"),
        "{value}"
    );
}

#[test]
fn a_page_import_carries_its_markdown_images_through_the_channel() {
    let folder = Folder::new("import-images");
    let (home, _host, _area) = workspace_with_page(&folder);
    let trip = folder.0.join("trip");
    std::fs::create_dir_all(trip.join("pics")).unwrap();
    std::fs::write(
        trip.join("Trip.md"),
        "# Trip\n\n![lisbon](pics/lisbon.png)\n",
    )
    .unwrap();
    std::fs::write(
        trip.join("pics/lisbon.png"),
        [0x89, b'P', b'N', b'G', 1, 2, 3],
    )
    .unwrap();
    let imported = ok(&home, &["page", "import", trip.to_str().unwrap()]);
    assert!(imported["page"].is_string(), "{imported}");
}

#[test]
fn code_read_and_code_set_go_through_the_channel_and_set_reads_the_new_text_from_stdin() {
    let folder = Folder::new("code");
    let home = folder.0.join("home");
    let host = Host::open(&home, &folder.0.join("replica")).unwrap();
    created(&host, Mutation::CreateCapabilities { id: None });
    let Created::Page(skill) = created(
        &host,
        Mutation::NewSkill {
            name: "budget".into(),
            description: "Checks a budget.".into(),
            id: None,
        },
    ) else {
        panic!("a Page")
    };
    let Created::Code(code) = created(
        &host,
        Mutation::AddSkillFile {
            skill,
            path: "budget_check.py".into(),
            page: None,
            code: None,
        },
    ) else {
        panic!("a Code document")
    };
    host.apply(Mutation::SetCodeText {
        code: code.clone(),
        text: "print(1)\n".into(),
    })
    .unwrap();
    host.remember(THREAD, "scribe");
    host.apply(Mutation::AllowAgentGrant {
        thread: THREAD.into(),
        profile: AgentProfileId::new("scribe"),
        role: Template::CanEdit.id(),
        area: None,
        expires: None,
    })
    .unwrap();

    let read = ok(&home, &["code", "read", &code.to_string()]);
    assert_eq!(read["name"], "budget_check.py");
    assert_eq!(read["text"], "print(1)\n");

    let changed = ok_with_input(&home, &["code", "set", &code.to_string()], "print(2)\n");
    assert!(changed["action"].is_string(), "{changed}");
    let reference = format!("liquid://code/{code}");
    assert_eq!(
        ok(&home, &["code", "read", &reference])["text"],
        "print(2)\n"
    );
}

#[test]
fn liq_sources_lists_repository_sources_and_their_view_tabs_and_never_rows() {
    let folder = Folder::new("sources");
    let (home, host, area) = workspace_with_page(&folder);
    created(
        &host,
        Mutation::AddRepositories {
            area: area.clone(),
            parent: None,
            repositories: vec![Repository {
                owner: "Open-Equilibrium".into(),
                name: "watershed".into(),
            }],
        },
    );

    created(
        &host,
        Mutation::AddSource {
            area: area.clone(),
            parent: None,
            name: "bank-export.csv".into(),
            kind: liquid_core::SourceKind::File,
        },
    );

    let listed = ok(&home, &["sources"]);

    let [source] = listed.as_array().unwrap().as_slice() else {
        panic!("{listed}")
    };
    assert_eq!(source["name"], "watershed");
    assert_eq!(source["repository"], "Open-Equilibrium/watershed");
    let keys: Vec<&str> = source
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys.len(), 4, "{keys:?}");
    let tabs = source["tabs"].as_array().unwrap();
    let open = tabs
        .iter()
        .find(|tab| tab["name"] == "Open" && tab["list"] == "pulls")
        .unwrap();
    assert!(
        open["link"]
            .as_str()
            .unwrap()
            .starts_with("liquid://source/")
    );
    assert_eq!(
        open["url"],
        "https://github.com/Open-Equilibrium/watershed/pulls?q=is%3Apr+is%3Aopen"
    );
    assert_eq!(open["partly"], false);
    let without = tabs
        .iter()
        .find(|tab| tab["name"] == "Without" && tab["list"] == "branches")
        .unwrap();
    assert_eq!(without["partly"], true);
    let tab_keys: Vec<&str> = open
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(tab_keys.len(), 6, "{tab_keys:?}");
}
