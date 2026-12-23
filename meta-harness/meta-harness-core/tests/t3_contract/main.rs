#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use base64::Engine as _;
use meta_harness_core::{
    Access, Agent, AgentCarry, AgentChange, AgentChangeKind, Blocks, CONNECTION_FILE,
    CapabilitySet, CarriedFile, Change, ChatEventKind, ClientKind, Delivery, Follows, GitAction,
    GitActionRequest, GitProgress, Host, HostConfig, InstructionOrigin, InstructionSource,
    ItemDetail, McpServer, NewAgent, NewRoutine, NewTask, Permissions, PullRequestQuery,
    ReviewVerdict, Schedule, ScheduleKind, ScheduledTask, Secret, Service, ServiceConfig,
    SetChoice, Sets, Snapshot, StartThread, TaskChange, TaskEdit, ThreadChange, ThreadSet,
    ThreadSummary, ThreadTools, ToolChanges, TurnStatus, ValueKind, Workspace, remote, t3_version,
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
mod deleted;
mod files;
mod git;
mod handoff;
mod issues;
mod links;
mod preview;
mod providers;
mod queue;
mod remote_access;
mod scheduled_tasks;
mod secrets;
mod service;
mod settings;
mod support;
mod terminal;
mod threads;
mod window;

use support::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_host_serves_independent_projects_then_applies_shared_changes_and_restarts() {
    let dir = tempdir::Dir::new();
    let home = dir.path();
    let (service, host) = start_service(home).await;
    settings::empty_usage(&host, home).await;
    tokio::join!(
        Box::pin(threads::revert_worktree(&host)),
        Box::pin(threads::placement(&host)),
        Box::pin(threads::streamed_reply(&host)),
        Box::pin(threads::reconnect(&host, &service)),
        Box::pin(threads::move_project(&host)),
        Box::pin(threads::tools(&host)),
        Box::pin(threads::setup_and_fresh_session(&host)),
        Box::pin(files::checkout_and_terminal(&host, home)),
        Box::pin(annotations::stored_records(&host, home)),
        Box::pin(secrets::answer_and_decline(&host)),
        Box::pin(secrets::store_pasted_key(&host)),
        Box::pin(git::project_operations(&host)),
        Box::pin(git::initial_branches(&host)),
        Box::pin(preview::relay(&host)),
        Box::pin(queue::queued_messages(&host)),
    );
    agents::changes(&host).await;
    agents::chat(&host).await;
    settings::round_trip(&host, home).await;
    scheduled_tasks::without_an_agent(&host, home).await;
    agents::rollover(service, &host, home).await;
}
