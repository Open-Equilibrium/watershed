#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use base64::Engine as _;
use meta_harness_core::{
    Access, Agent, AgentCarry, AgentChange, AgentChangeKind, Blocks, CONNECTION_FILE,
    CapabilitySet, CarriedFile, Change, ChatEventKind, Choices, ClientKind, Delivery, Follows,
    GitAction, GitActionRequest, GitProgress, Host, HostConfig, InstructionOrigin,
    InstructionSource, ItemDetail, McpServer, NewAgent, NewRoutine, NewTask, Permissions,
    PullRequestQuery, Reach, ReviewVerdict, Schedule, ScheduleKind, ScheduledTask, Secret, Service,
    ServiceConfig, SetChoice, Sets, Snapshot, StartThread, TASK_CHANGED, TaskChange, TaskEdit,
    ThreadChange, ThreadSet, ThreadSummary, ThreadTools, ToolChanges, TurnStatus, ValueKind,
    Workspace, remote, t3_version,
};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tokio::io::AsyncReadExt;

#[path = "../common/mod.rs"]
mod common;
use common::*;

mod accounts;
mod agents;
mod annotations;
mod arrived;
mod deleted;
mod device_calls;
mod files;
mod git;
mod handoff;
mod issues;
mod leftover;
mod links;
mod lost_tools;
mod moves;
mod own_routines;
mod preview;
mod providers;
mod queue;
mod remote_access;
mod requested;
mod scheduled_tasks;
mod secrets;
mod service;
mod settings;
mod support;
mod terminal;
mod threads;
mod updates;
mod window;
mod workflows;

use support::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_host_runs_threads_of_two_projects_at_once_and_keeps_them_apart() {
    let (dir, one, home) = fixture();
    let two = dir.path().join("two");
    seed_repo(&two);
    let (_, host) = &start_service(&home).await;
    let begin = async |repo: &Path, word: &str| {
        let project = host.project(repo).await.unwrap();
        let text = format!("append {word}");
        let first = start(&text, Workspace::Checkout, Permissions::FullAccess);
        let thread = project.start(first).await.unwrap();
        wait(&thread, completed(1)).await;
        tell(&thread, "wait").await;
        until_running(&thread).await;
        (project, thread)
    };
    let (first, second) = tokio::join!(begin(&one, "one"), begin(&two, "two"));
    first.1.stop().await.unwrap();
    for ((project, thread), repo, word) in [(&first, &one, "one"), (&second, &two, "two")] {
        let listed = project.threads().await.unwrap();
        let ids: Vec<&str> = listed.iter().map(|listed| listed.id.as_str()).collect();
        assert_eq!(ids, [thread.id()]);
        assert_eq!(
            thread.snapshot().await.unwrap().turns[0].prompt,
            format!("append {word}")
        );
        let written = std::fs::read_to_string(repo.join("contract.txt")).unwrap();
        assert_eq!(written, format!("{word}\n"));
    }
    assert_eq!(
        second.1.snapshot().await.unwrap().turns[1].status,
        TurnStatus::Running
    );
    second.1.stop().await.unwrap();
}
