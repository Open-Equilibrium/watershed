#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use liquid_bridge::harness::Host;
use liquid_core::{
    AgentProfileId, AreaId, BlockId, Created, FieldKind, Mutation, Place, RowId, Template,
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
            name: "Private".into(),
        },
    ) else {
        panic!("an Area")
    };
    let Created::Page(budget) = created(
        &host,
        Mutation::CreatePage {
            area: area.clone(),
            parent: None,
            title: "Budget".into(),
        },
    ) else {
        panic!("a Page")
    };
    host.apply(Mutation::CreatePage {
        area: area.clone(),
        parent: None,
        title: "Budget".into(),
    })
    .unwrap();
    host.apply(Mutation::CreateArea {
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
