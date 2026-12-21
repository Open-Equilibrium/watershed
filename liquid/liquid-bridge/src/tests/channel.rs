use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::{Arc, Mutex};

use liquid_channel::{MAX_CLIENTS, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Response};
use liquid_core::{
    Actor, AgentProfileId, LIQUID_AI, Mutation, OTHER_AGENTS, Origin, Request, Template,
};
use serde_json::json;

use super::workspace::{Folder, Memory, query, resource};
use crate::api::replica::LiquidWorkspace;
use crate::api::workspace::{BridgeQueryKind, BridgeResourceKind};
use crate::channel::{answer, link_liq};
use crate::state::state_of;
use crate::threads;

fn short(name: &str) -> Folder {
    let dir = std::path::PathBuf::from("/tmp").join(format!("lqb-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Folder(dir)
}

fn no_runtime() -> Result<liquid_core::AppRuntime, liquid_core::Error> {
    Err(liquid_core::Error::App(
        "no App runtime in this test".into(),
    ))
}

fn ask(path: &Path, line: &[u8]) -> Response {
    let mut stream = UnixStream::connect(path).unwrap();
    let _ = stream.write_all(line);
    let _ = stream.write_all(b"\n");
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).unwrap();
    serde_json::from_str(&answer).unwrap()
}

fn allow_scribe(workspace: &LiquidWorkspace, path: &Path, thread: &str) {
    let mut inner = state_of(&workspace.inner).unwrap();
    let owner = inner.workspace.owner().clone();
    inner
        .workspace
        .apply(Request {
            actor: Actor::Person(owner),
            origin: Origin::Ui,
            mutation: Mutation::AllowAgentGrant {
                thread: thread.into(),
                profile: AgentProfileId::new("scribe"),
                role: Template::CanEdit.id(),
                area: None,
                expires: None,
            },
        })
        .unwrap();
    threads::remember(&threads::folder_of(path), thread, "scribe").unwrap();
}

#[test]
fn an_oversize_request_is_refused_naming_the_cap() {
    let folder = short("oversize");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), no_runtime)
            .unwrap();
    workspace.serve(&path).unwrap();
    let refused = ask(&path, &vec![b'x'; MAX_REQUEST_BYTES + 1]);
    assert!(!refused.ok);
    let error = refused.error.unwrap();
    assert_eq!(error.code, "too_large");
    assert_eq!(error.limit, Some(MAX_REQUEST_BYTES as u64));
}

#[test]
fn the_channel_serves_at_most_max_clients_at_once_and_names_the_cap() {
    let folder = short("busy");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), no_runtime)
            .unwrap();
    workspace.serve(&path).unwrap();
    let idle: Vec<UnixStream> = (0..MAX_CLIENTS)
        .map(|_| UnixStream::connect(&path).unwrap())
        .collect();
    let error = ask(&path, br#"{"thread":"t","command":"status","args":null}"#)
        .error
        .unwrap();
    assert_eq!(error.code, "busy");
    assert_eq!(error.limit, Some(MAX_CLIENTS as u64));
    drop(idle);
}

#[test]
fn an_answer_over_the_cap_is_replaced_by_a_too_large_failure_naming_the_cap() {
    let (near, far) = UnixStream::pair().unwrap();
    answer(&near, &Ok(json!("x".repeat(MAX_RESPONSE_BYTES)))).unwrap();
    let mut line = String::new();
    BufReader::new(far).read_line(&mut line).unwrap();
    let error = serde_json::from_str::<Response>(&line)
        .unwrap()
        .error
        .unwrap();
    assert_eq!(error.code, "too_large");
    assert_eq!(error.limit, Some(MAX_RESPONSE_BYTES as u64));
}

#[test]
fn a_workspace_stays_open_with_the_channel_off_and_keeps_the_reason() {
    let folder = short("off");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut serving =
        LiquidWorkspace::open_at(&folder.0.join("first"), &Memory::default(), no_runtime).unwrap();
    serving.serve(&path).unwrap();
    let mut off =
        LiquidWorkspace::open_at(&folder.0.join("second"), &Memory::default(), no_runtime).unwrap();
    off.serve_or_note(Ok(path.clone()));
    let reason = off.channel_notice().unwrap();
    assert!(reason.contains("another Liquid session serves the channel"));
    assert_eq!(
        std::fs::read_to_string(liquid_channel::off_path(&path)).unwrap(),
        reason
    );
}

#[test]
fn a_grant_ends_when_a_later_host_listing_no_longer_holds_its_thread() {
    let _listing = super::LISTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let folder = short("ended");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), no_runtime)
            .unwrap();
    workspace.serve(&path).unwrap();
    for thread in ["gone", "kept"] {
        allow_scribe(&workspace, &path, thread);
    }
    threads::observe(threads::now_ms() + 1_000, vec!["kept".into()]);
    let ended = ask(
        &path,
        br#"{"thread":"gone","command":"status","args":null}"#,
    );
    assert_eq!(ended.error.unwrap().code, "no_grant");
    let kept = ask(
        &path,
        br#"{"thread":"kept","command":"status","args":null}"#,
    );
    assert!(kept.ok);
}

#[test]
fn an_ended_grant_is_announced_to_the_workspace_s_watchers() {
    let _listing = super::LISTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let folder = short("ended-announced");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), no_runtime)
            .unwrap();
    workspace.serve(&path).unwrap();
    for thread in ["gone", "kept"] {
        allow_scribe(&workspace, &path, thread);
    }
    let seen = Arc::new(Mutex::new(0));
    let sink = Arc::clone(&seen);
    workspace
        .watch(1, resource(BridgeResourceKind::Workspace), move |_| {
            *sink.lock().unwrap() += 1;
            true
        })
        .unwrap();
    let before = *seen.lock().unwrap();
    threads::observe(threads::now_ms() + 1_000, vec!["kept".into()]);
    let kept = ask(
        &path,
        br#"{"thread":"kept","command":"status","args":null}"#,
    );
    assert!(kept.ok);
    assert!(*seen.lock().unwrap() > before);
}

#[test]
fn a_call_before_its_thread_is_registered_takes_the_registered_profile_once_allowed() {
    let folder = short("registered-late");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), no_runtime)
            .unwrap();
    workspace.serve(&path).unwrap();
    let early = ask(
        &path,
        br#"{"thread":"early","command":"status","args":null}"#,
    );
    assert_eq!(early.error.unwrap().code, "no_grant");
    threads::remember(&threads::folder_of(&path), "early", LIQUID_AI).unwrap();
    let requested = workspace
        .query(query(BridgeQueryKind::AgentGrants))
        .unwrap()
        .agent_grants;
    assert_eq!(requested[0].profile, LIQUID_AI);
    workspace
        .allow_agent_grant(
            "early".into(),
            OTHER_AGENTS.into(),
            Template::CanView.id().to_string(),
            None,
            Some(threads::now_ms() + 3_600_000),
        )
        .unwrap();
    let granted = ask(
        &path,
        br#"{"thread":"early","command":"status","args":null}"#,
    );
    assert_eq!(granted.result.unwrap()["agent"], LIQUID_AI);
}

#[test]
fn a_thread_s_request_for_access_is_announced_to_the_workspace_s_watchers() {
    let folder = short("announced");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), no_runtime)
            .unwrap();
    workspace.serve(&path).unwrap();
    let seen = Arc::new(Mutex::new(0));
    let sink = Arc::clone(&seen);
    workspace
        .watch(1, resource(BridgeResourceKind::Workspace), move |_| {
            *sink.lock().unwrap() += 1;
            true
        })
        .unwrap();
    let asked = ask(
        &path,
        br#"{"thread":"waiting","command":"status","args":null}"#,
    );
    assert_eq!(asked.error.unwrap().code, "no_grant");
    assert_eq!(*seen.lock().unwrap(), 2);
}

#[test]
fn a_repeated_request_for_access_is_not_announced_again() {
    let folder = short("announced-once");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), no_runtime)
            .unwrap();
    workspace.serve(&path).unwrap();
    let seen = Arc::new(Mutex::new(0));
    let sink = Arc::clone(&seen);
    workspace
        .watch(1, resource(BridgeResourceKind::Workspace), move |_| {
            *sink.lock().unwrap() += 1;
            true
        })
        .unwrap();
    let line = br#"{"thread":"waiting","command":"status","args":null}"#;
    assert_eq!(ask(&path, line).error.unwrap().code, "no_grant");
    let announced = *seen.lock().unwrap();
    assert_eq!(ask(&path, line).error.unwrap().code, "no_grant");
    assert_eq!(*seen.lock().unwrap(), announced);
}

#[test]
fn a_liq_link_that_cannot_be_made_is_its_own_notice() {
    let folder = short("liq-link");
    let blocked = folder.0.join("blocked");
    std::fs::write(&blocked, b"a file").unwrap();
    let notice = link_liq(&blocked.join("bin/liq"), &folder.0.join("liq")).unwrap();
    assert!(
        notice.starts_with("Liquid could not link liq: "),
        "{notice}"
    );
    assert!(link_liq(&folder.0.join("bin/liq"), &folder.0.join("liq")).is_none());
}

#[test]
fn closing_the_channel_ends_its_accept_thread_even_when_the_socket_path_is_gone() {
    let folder = short("teardown");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), no_runtime)
            .unwrap();
    workspace.serve(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let inner = std::sync::Arc::clone(&workspace.inner);
    workspace.channel = None;
    assert_eq!(std::sync::Arc::weak_count(&inner), 0);
}
