use meta_harness_core::{
    ChatItem, ChecksState, Group, HostResources, ItemDetail, ItemId, ItemKind, Lineage, LineageRow,
    Placement, ProjectScript, PullRequestState, Relation, Repository, ThreadChange,
    ThreadPullRequest, ThreadState, ThreadSummary, TurnId,
};

use crate::api::details::{BridgeLineageGroup, BridgeLineageRelation};
use crate::api::events::{BridgeChangeStatus, BridgeItemKind};
use crate::api::session::{
    BridgeChecksState, BridgePullRequestState, BridgeThreadChange, BridgeThreadPullRequest,
    BridgeThreadState,
};
use crate::convert;

#[test]
fn repositories_scripts_and_the_host_load_cross_with_their_counts_and_paths() {
    let repositories = convert::repositories(vec![Repository {
        name: "app".to_owned(),
        repository_path: "/work/app".to_owned(),
        cwd: "/work/app/src".to_owned(),
        branch: Some("main".to_owned()),
        is_repository: true,
        changed_files: 3,
        insertions: 10,
        deletions: 2,
        pull_request: Some(42),
    }]);
    assert_eq!(repositories[0].cwd, "/work/app/src");
    assert_eq!(
        (
            repositories[0].changed_files,
            repositories[0].insertions,
            repositories[0].deletions,
            repositories[0].pull_request,
        ),
        (3, 10, 2, Some(42))
    );

    let scripts = convert::project_scripts(vec![ProjectScript {
        id: "dev".to_owned(),
        name: "Dev".to_owned(),
        icon: "play".to_owned(),
        command: "npm run dev".to_owned(),
    }]);
    assert_eq!(scripts[0].command, "npm run dev");

    let load = convert::host_resources(HostResources {
        cpu_utilization: Some(0.5),
        cpu_count: 8,
        available_memory_bytes: 1024,
        total_memory_bytes: 4096,
        disk_free_bytes: None,
        disk_total_bytes: Some(9),
    });
    assert_eq!(
        (
            load.cpu_count,
            load.available_memory_bytes,
            load.total_memory_bytes,
            load.disk_free_bytes,
            load.disk_total_bytes,
        ),
        (8, 1024, 4096, None, Some(9))
    );
}

#[test]
fn each_thread_change_the_bridge_names_is_the_change_the_host_makes() {
    for (change, expected) in [
        (BridgeThreadChange::Pin, ThreadChange::Pin),
        (BridgeThreadChange::Unpin, ThreadChange::Unpin),
        (BridgeThreadChange::Settle, ThreadChange::Settle),
        (BridgeThreadChange::Unsettle, ThreadChange::Unsettle),
        (BridgeThreadChange::Unsnooze, ThreadChange::Unsnooze),
        (BridgeThreadChange::MarkUnread, ThreadChange::MarkUnread),
    ] {
        assert_eq!(convert::thread_change(change), expected);
    }
}

#[test]
fn a_diff_path_in_quotes_is_read_with_its_escapes_undone() {
    let diff = r#"diff --git "a/tab\tname.txt" "b/tab\tname.txt"
new file mode 100644
--- /dev/null
+++ "b/tab\tname.txt"
@@ -0,0 +1 @@
+one
"#;
    assert_eq!(
        convert::diff_files(diff)
            .iter()
            .map(|(file, _)| (file.path.clone(), file.status))
            .collect::<Vec<_>>(),
        [("tab\tname.txt".to_owned(), BridgeChangeStatus::Added)]
    );
}

#[test]
fn a_lineage_crosses_with_each_relation_group_and_its_counts() {
    let relations = [
        Relation::ContextTransfer,
        Relation::Subagent,
        Relation::ParentAgent,
        Relation::Fork,
        Relation::ParentThread,
        Relation::SideChat,
    ];
    let groups = [
        Group::Related,
        Group::Active,
        Group::Previous,
        Group::SideChats,
    ];
    let rows = relations
        .iter()
        .zip(groups.iter().cycle())
        .map(|(relation, group)| LineageRow {
            thread: "t".to_owned(),
            relation: *relation,
            group: *group,
            title: "Run tests".to_owned(),
            status: Some("running".to_owned()),
            status_label: "Running".to_owned(),
            failed: false,
            started_ms: Some(5),
            ended_ms: None,
            merge_target: false,
            stop_subagent: Some("sub-1".to_owned()),
        })
        .collect();
    let bridged = convert::lineage(Lineage {
        rows,
        running: 2,
        side_chats_running: 1,
        can_disconnect: true,
        merge_target_title: Some("Main thread".to_owned()),
        merge_ready: false,
        can_merge: true,
    });

    assert_eq!(
        bridged
            .rows
            .iter()
            .map(|row| row.relation)
            .collect::<Vec<_>>(),
        [
            BridgeLineageRelation::ContextTransfer,
            BridgeLineageRelation::Subagent,
            BridgeLineageRelation::ParentAgent,
            BridgeLineageRelation::Fork,
            BridgeLineageRelation::ParentThread,
            BridgeLineageRelation::SideChat,
        ]
    );
    assert_eq!(bridged.rows[3].group, BridgeLineageGroup::SideChats);
    assert_eq!(bridged.rows[0].started_ms, Some(5));
    assert_eq!(bridged.rows[0].stop_subagent.as_deref(), Some("sub-1"));
    assert_eq!((bridged.running, bridged.side_chats_running), (2, 1));
    assert_eq!(bridged.merge_target_title.as_deref(), Some("Main thread"));
    assert!(bridged.can_disconnect && bridged.can_merge && !bridged.merge_ready);
}

#[test]
fn a_diff_path_with_octal_and_quote_escapes_is_read_as_its_text() {
    let diff = r#"diff --git "a/caf\303\251 \"q\".txt" "b/caf\303\251 \"q\".txt"
new file mode 100644
--- /dev/null
+++ "b/caf\303\251 \"q\".txt"
@@ -0,0 +1 @@
+one
"#;
    assert_eq!(
        convert::diff_files(diff)
            .iter()
            .map(|(file, _)| file.path.clone())
            .collect::<Vec<_>>(),
        ["café \"q\".txt".to_owned()]
    );
}

#[test]
fn every_thread_state_and_transcript_kind_keeps_its_own_name_across_the_bridge() {
    let summary = |state, pull_request| {
        convert::thread_summary(ThreadSummary {
            id: "t".to_owned(),
            title: "Title".to_owned(),
            updated_ms: None,
            branch: None,
            worktree: None,
            running: false,
            archived: false,
            visited_ms: None,
            state,
            placement: Placement::default(),
            regenerating_title: false,
            pull_request,
        })
    };
    for ((state, checks), expected) in [
        (
            (PullRequestState::Open, ChecksState::Passing),
            (BridgePullRequestState::Open, BridgeChecksState::Passing),
        ),
        (
            (PullRequestState::Draft, ChecksState::Failing),
            (BridgePullRequestState::Draft, BridgeChecksState::Failing),
        ),
        (
            (PullRequestState::Merged, ChecksState::Running),
            (BridgePullRequestState::Merged, BridgeChecksState::Running),
        ),
        (
            (PullRequestState::Closed, ChecksState::None),
            (BridgePullRequestState::Closed, BridgeChecksState::None),
        ),
    ] {
        let pull_request = ThreadPullRequest {
            number: 9,
            state,
            checks,
        };
        assert_eq!(
            summary(None, Some(pull_request)).pull_request,
            Some(BridgeThreadPullRequest {
                number: 9,
                state: expected.0,
                checks: expected.1,
            })
        );
    }
    for (state, expected) in [
        (
            ThreadState::PendingApproval,
            BridgeThreadState::PendingApproval,
        ),
        (ThreadState::AwaitingInput, BridgeThreadState::AwaitingInput),
        (ThreadState::Working, BridgeThreadState::Working),
        (ThreadState::Connecting, BridgeThreadState::Connecting),
        (ThreadState::Waiting, BridgeThreadState::Waiting),
        (ThreadState::Failed, BridgeThreadState::Failed),
        (ThreadState::Completed, BridgeThreadState::Completed),
    ] {
        assert_eq!(summary(Some(state), None).state, Some(expected));
    }
    for (kind, expected) in [
        (ItemKind::UserMessage, BridgeItemKind::UserMessage),
        (ItemKind::AssistantMessage, BridgeItemKind::AssistantMessage),
        (ItemKind::Reasoning, BridgeItemKind::Reasoning),
        (ItemKind::CommandExecution, BridgeItemKind::CommandExecution),
        (ItemKind::FileChange, BridgeItemKind::FileChange),
        (ItemKind::DynamicToolCall, BridgeItemKind::DynamicToolCall),
        (ItemKind::Error, BridgeItemKind::Error),
        (ItemKind::TaskList, BridgeItemKind::TaskList),
        (ItemKind::ProposedPlan, BridgeItemKind::ProposedPlan),
    ] {
        let transcript = convert::transcript_item(ChatItem {
            id: ItemId(1),
            turn: TurnId(1),
            kind,
            detail: ItemDetail::None,
            text: String::new(),
            status: None,
            duration_ms: None,
        });
        assert_eq!(transcript.item.kind, expected);
    }
}
