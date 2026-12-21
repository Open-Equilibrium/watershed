#![cfg(windows)]
#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use meta_harness_core::{CONNECTION_FILE, Permissions, Service, TurnStatus, Workspace, remote};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

fn alive(pid: u32) -> bool {
    let listing = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&listing.stdout).contains(&format!("\"{pid}\""))
}

fn readers(path: &Path) -> String {
    let listing = Command::new("icacls").arg(path).output().unwrap();
    String::from_utf8_lossy(&listing.stdout).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_windows_host_runs_a_turn_keeps_its_token_private_and_stops_t3_with_its_agents() {
    let (_dir, repo, home) = fixture();
    let service = Service::start(service_config(&home))
        .await
        .expect("the service starts");
    let host = remote::Host::connect(&home, "contract")
        .await
        .expect("a client connects");

    let access = readers(&home.join(CONNECTION_FILE));
    let user = std::env::var("USERNAME").unwrap();
    assert!(access.contains(&user), "{access}");
    for other in ["Everyone", "BUILTIN\\Users", "Authenticated Users"] {
        assert!(!access.contains(other), "{other} reads the token: {access}");
    }

    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start(
            "append first",
            Workspace::Checkout,
            Permissions::FullAccess,
        ))
        .await
        .unwrap();
    wait(&thread, |s| {
        s.turns.iter().any(|t| t.status == TurnStatus::Completed)
    })
    .await;
    assert_eq!(
        std::fs::read_to_string(repo.join("contract.txt"))
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["first"]
    );

    thread
        .send_with("wait", false, Default::default())
        .await
        .unwrap();
    wait(&thread, |s| {
        s.turns.iter().any(|t| t.status == TurnStatus::Running)
    })
    .await;
    let runtime: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(home.join("t3/userdata/server-runtime.json")).unwrap(),
    )
    .unwrap();
    let server = u32::try_from(runtime["pid"].as_u64().unwrap()).unwrap();
    assert!(alive(server));
    service.stop().await;
    for _ in 0..50 {
        if !alive(server) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!alive(server), "T3 still runs after shutdown");
}
