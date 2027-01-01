use std::collections::BTreeMap;

use crate::config::{
    ApplyReport, Blocks, Change, Choices, Current, Follows, HostSets, LogEntry, McpServer,
    Proposal, Sets, Submission, SyntaxCheck, ValueKind, Versions,
};
use crate::event::Secret;
use crate::requests::Begins::{self, *};

requests! {
    ConfigCall of Host {
        [Nothing] Current => config -> Current;
        [Nothing] Propose { summary: String, changes: Vec<Change> } => propose -> u64;
        [Nothing] Submit { summary: String, submission: Box<Submission> } => submit_config -> u64;
        [Nothing] ApproveReviewed { number: u64, revision: u64, digest: String } => approve_reviewed -> Current;
        [Nothing] Revert(revision: u64) => propose_revert -> u64;
        [Nothing] Pending => pending -> Vec<Proposal>;
        [Nothing] Approve(number: u64) => approve -> Current;
        [Nothing] Reject(number: u64) => reject -> ();
        [Nothing] Log => log -> Vec<LogEntry>;
        [Nothing] SetValue { server: String, kind: ValueKind, key: String, value: Secret }
            => set_value -> ();
        [Nothing] Follows => follows -> Option<Follows>;
        [Nothing] Follow(follows: Follows) => follow -> ();
        [Nothing] Apply {
            workspace: Follows,
            blocks: Blocks,
            sets: Option<Box<Sets>>,
            choices: Choices,
        } => apply -> ApplyReport;
        [Nothing] Compare { workspace: String, blocks: Blocks } => compare -> ApplyReport;
        [Nothing] Check { file: String, text: String, mcp_server: bool } => check -> SyntaxCheck;
        [Nothing] Sets => sets -> HostSets;
        [Nothing] Versions => versions -> Versions;
        [Nothing] SetVersionCheck(on: bool) => set_version_check -> ();
        [Nothing] FixVersion(server: McpServer) => fix_version -> McpServer;
        [Nothing] SetThreads => set_threads -> BTreeMap<String, u64>;
    }
}
