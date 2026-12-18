#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use base64::Engine as _;
use meta_harness_core::{
    Access, AcpAgent, AgentCarry, AgentChange, AgentChangeKind, CONNECTION_FILE, CarriedFile,
    Change, ClientKind, GitAction, GitActionRequest, GitProgress, Host, HostConfig, ItemDetail,
    LineCount, McpServer, ModelChoice, NewAgent, NewRoutine, Permissions, PullRequestQuery,
    ReviewVerdict, Schedule, ScheduleKind, Secret, Service, ServiceConfig, Snapshot, StartThread,
    ThreadChange, ThreadSummary, TurnStatus, ValueKind, Workspace, remote, t3_version,
};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tokio::io::AsyncReadExt;

mod agents;
mod annotations;
mod attachments;
mod browser;
mod files;
mod git;
mod handoff;
mod issues;
mod links;
mod preview;
mod projects;
mod providers;
mod remote_access;
mod reviews;
mod secrets;
mod service;
mod support;
mod terminal;
mod threads;
mod usage;
mod workflows;

use support::*;
