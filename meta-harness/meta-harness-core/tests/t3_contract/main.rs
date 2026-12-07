#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use base64::Engine as _;
use futures_util::FutureExt;
use meta_harness_core::{
    Access, AcpAgent, AgentCarry, AgentChange, AgentChangeKind, AgentEvent, CONNECTION_FILE,
    CarriedFile, Change, ChatItem, ClientKind, GitAction, GitActionRequest, GitProgress, Host,
    HostConfig, ItemDetail, LineCount, ModelChoice, ModelFavorite, NewAgent, NewRoutine,
    Permissions, ProjectScript, PullRequestQuery, Repository, Request, ReviewVerdict, Schedule,
    ScheduleKind, Service, ServiceConfig, Snapshot, StartThread, ThreadChange, ThreadSummary,
    TurnStatus, Workspace, remote, t3_version,
};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tokio::io::AsyncReadExt;

mod agents;
mod attachments;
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
mod service;
mod support;
mod terminal;
mod threads;
mod usage;
mod workflows;

use support::*;
