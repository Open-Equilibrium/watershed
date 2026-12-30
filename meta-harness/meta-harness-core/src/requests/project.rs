use crate::requests::Begins::{self, *};
use crate::{StartThread, ThreadChange, ThreadSummary};

requests! {
    ProjectCall of Project answered by crate::Project {
        [Nothing] Threads => threads -> Vec<ThreadSummary>;
        [Nothing] Find;
        [New(start.permissions)] Start(start: StartThread);
        [Nothing] Open(thread: String);
        [Nothing] OnlyThreadInWorktree(thread: Box<ThreadSummary>)
            => only_thread_in_worktree -> bool;
        [Nothing] Delete { thread: Box<ThreadSummary>, worktree: bool } => delete -> (), by_service;
        [Nothing] DeleteUnused(thread: String) => delete_unused -> bool, by_service;
        [Nothing] Archive { thread: String, archived: bool } => archive -> ();
        [Nothing] Rename { thread: String, title: String } => rename -> ();
        [match change {
            ThreadChange::WatchPullRequest { watching: true, .. } => Later(thread),
            _ => Nothing,
        }]
        Change { thread: String, change: ThreadChange } => change -> ();
        [Nothing] MoveThread { thread: String, root: Option<String> } => move_thread -> ();
    }
}
