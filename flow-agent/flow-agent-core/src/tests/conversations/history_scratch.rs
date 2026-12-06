use super::super::helpers::empty_workspace;
use super::{
    append_uncertain_provider_intent, create_terminal_review_run, entry, file_tree_bytes,
    history_support::{
        assert_history_validation_scratch_is_empty, history_validation_root,
        stale_history_validation_scratch, write_history_records,
    },
};
use crate::runtime::{
    conversations::{
        ConversationEntry, HistoryScratchStage, MAX_CONVERSATION_SCAN_RECORDS,
        abandon_history_index_scratch_for_test, abandon_history_index_scratches_for_test,
        append_run_attempt_result, complete_history_index_scratch_for_test,
        history_index_limits_for_test, read_conversation_history,
        reserve_conversation_continuation, set_history_index_available_space_for_test,
        set_history_index_sort_record_limit_for_test,
        take_history_index_metrics_for_test, with_history_scratch_stage_observer_for_test,
    },
    run_attempts::{RunAttemptKind, RunAttemptOutcome, RunAttemptResult},
    types::RuntimeError,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

fn linear_history(count: usize) -> Vec<ConversationEntry> {
    (0..count)
        .map(|index| {
            let parent = (index > 0).then(|| format!("entry-{:04}", index - 1));
            entry(
                &format!("entry-{index:04}"),
                parent.as_deref(),
                "review-1",
                1,
            )
        })
        .collect()
}

#[test]
fn conversation_history_scratch_budget() {
    let workspace = empty_workspace("conversation-history-active-read-bound");
    create_terminal_review_run(&workspace);
    write_history_records(
        &workspace,
        "review",
        linear_history(MAX_CONVERSATION_SCAN_RECORDS + 1),
    );

    let history = read_conversation_history(&workspace, "review")
        .expect("valid history continues across scan quanta");
    assert_eq!(history.len(), MAX_CONVERSATION_SCAN_RECORDS + 1);
    assert_eq!(
        history.last().map(|entry| entry.entry_id.as_str()),
        Some("entry-4096")
    );
    let metrics = take_history_index_metrics_for_test().expect("index metrics are recorded");
    let (memory_limit, scratch_per_entry, work_reserve, scratch_limit) =
        history_index_limits_for_test(metrics.entries).expect("scratch limit is representable");
    assert_eq!(metrics.entries, (MAX_CONVERSATION_SCAN_RECORDS + 1) as u64);
    assert_eq!(metrics.scratch_limit, scratch_limit);
    assert_eq!(
        scratch_limit,
        metrics
            .entries
            .checked_mul(scratch_per_entry)
            .and_then(|bytes| bytes.checked_add(work_reserve))
            .expect("boundary scratch limit is representable")
    );
    assert!(metrics.scratch_peak <= metrics.scratch_limit);
    assert!(metrics.memory_bound <= memory_limit);
    assert!(metrics.work <= metrics.work_limit);
    assert_history_validation_scratch_is_empty(&workspace);
}

#[test]
fn conversation_history_rejects_each_graph_corruption_class() {
    let workspace = empty_workspace("conversation-history-graph-corruption");
    create_terminal_review_run(&workspace);
    for (prefix_len, sort_limit) in [(2, Some(2)), (MAX_CONVERSATION_SCAN_RECORDS + 1, None)] {
        let last = format!("entry-{:04}", prefix_len - 1);
        for (name, suffix, expected) in [
            (
                "duplicate",
                vec![entry("entry-0000", Some(last.as_str()), "review-1", 1)],
                "duplicated",
            ),
            (
                "missing-parent",
                vec![entry("entry-4097", Some("missing"), "review-1", 1)],
                "does not precede",
            ),
            (
                "later-parent",
                vec![
                    entry("entry-4097", Some("entry-4098"), "review-1", 1),
                    entry("entry-4098", Some(last.as_str()), "review-1", 1),
                ],
                "does not precede",
            ),
        ] {
            write_history_records(
                &workspace,
                "review",
                linear_history(prefix_len).into_iter().chain(suffix),
            );
            set_history_index_sort_record_limit_for_test(sort_limit);
            let result = read_conversation_history(&workspace, "review");
            set_history_index_sort_record_limit_for_test(None);

            let error = result.expect_err("graph corruption must fail closed");
            assert!(error.to_string().contains(expected), "{name}: {error}");
            assert_history_validation_scratch_is_empty(&workspace);
        }
    }
}

fn stale_scratches_with_runs(workspace: &Path, scratches: usize, runs: usize) -> Vec<PathBuf> {
    let stale = abandon_history_index_scratches_for_test(workspace, "review", scratches)
        .expect("crash-stale scratch inventory is created");
    for (scratch_index, scratch) in stale.iter().enumerate() {
        for run_index in 0..runs {
            fs::write(
                scratch.join(format!("g000-r{run_index:016}.bin")),
                format!("sorted run {scratch_index} {run_index}"),
            )
            .expect("canonical stale run writes");
        }
    }
    stale
}

#[test]
fn history_scratch_cleanup_validates_inventory_and_members_before_effects() {
    for (scratches, runs) in [(1, 0), (32, 0), (1, 1), (1, 64)] {
        let workspace = empty_workspace(&format!(
            "history-scratch-bounded-cleanup-{scratches}-{runs}"
        ));
        let stale = stale_scratches_with_runs(&workspace, scratches, runs);

        complete_history_index_scratch_for_test(&workspace, "review")
            .expect("valid stale scratch is reclaimed");

        assert!(
            stale.iter().all(|path| !path.exists()),
            "all valid stale scratch is reclaimed"
        );
        assert_history_validation_scratch_is_empty(&workspace);
    }

    for (scratches, runs) in [(8, 0), (2, 4)] {
        let workspace = empty_workspace(&format!(
            "history-scratch-validate-before-effects-{scratches}-{runs}"
        ));
        let stale = stale_scratches_with_runs(&workspace, scratches, runs);
        fs::write(
            stale
                .last()
                .expect("unsafe control exists")
                .join("foreign.bin"),
            b"foreign scratch bytes",
        )
        .expect("unsafe control writes");
        let before = file_tree_bytes(&history_validation_root(&workspace));

        let error = complete_history_index_scratch_for_test(&workspace, "review")
            .expect_err("unsafe scratch prevents every cleanup effect");

        assert!(error.to_string().contains("scratch contains foreign bytes"));
        assert_eq!(
            file_tree_bytes(&history_validation_root(&workspace)),
            before,
            "first-pass validation failure preserves every scratch byte"
        );
    }
}

#[test]
fn history_scratch_cleanup_returns_while_a_peer_holds_the_root_lease() {
    for invalid_history in [false, true] {
        let workspace = empty_workspace(&format!("history-scratch-busy-cleanup-{invalid_history}"));
        create_terminal_review_run(&workspace);
        append_uncertain_provider_intent(&workspace);
        append_run_attempt_result(
            &workspace,
            "review",
            "review-1",
            &RunAttemptResult {
                attempt_id: "provider-001".to_owned(),
                attempt_kind: RunAttemptKind::Provider,
                outcome: RunAttemptOutcome::Completed,
                classification: None,
                exit_code: None,
                timestamp: "2026-07-30T12:00:01Z".to_owned(),
                durable_output: None,
            },
        )
        .expect("Run completion commits before history validation");
        let mut records = vec![entry("root", None, "review-1", 1)];
        if invalid_history {
            records.push(entry("root", Some("root"), "review-1", 1));
        }
        write_history_records(&workspace, "review", &records);
        let conversation = crate::tests::helpers::workspace_session_dir(&workspace).join("review");
        let durable_before = file_tree_bytes(&conversation);
        let root = history_validation_root(&workspace);
        let worker_workspace = workspace.to_path_buf();
        let (before_cleanup, before_cleanup_rx) = mpsc::channel();
        let (resume_cleanup, resume_cleanup_rx) = mpsc::channel();
        let (completed, completed_rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = with_history_scratch_stage_observer_for_test(
                move |stage| {
                    if stage == HistoryScratchStage::BeforeCleanup {
                        before_cleanup.send(()).expect("cleanup boundary reports");
                        resume_cleanup_rx.recv().expect("cleanup boundary releases");
                    }
                },
                || read_conversation_history(&worker_workspace, "review"),
            );
            completed.send(()).expect("cleanup completion reports");
            result
        });
        before_cleanup_rx.recv().expect("worker reaches cleanup");
        let root_lease = fs::File::options()
            .read(true)
            .write(true)
            .open(root.join("lease"))
            .expect("peer opens the root lease");
        root_lease
            .try_lock()
            .expect("live peer holds the root lease");
        let scratch_before = file_tree_bytes(&root);
        resume_cleanup.send(()).expect("worker attempts cleanup");
        let completed_while_held = completed_rx.recv_timeout(Duration::from_secs(5));
        let scratch_after = file_tree_bytes(&root);
        drop(root_lease);
        let result = worker.join().expect("cleanup worker joins");

        assert!(
            completed_while_held.is_ok(),
            "cleanup must return while the live peer retains its root lease"
        );
        assert_eq!(
            scratch_after, scratch_before,
            "busy cleanup preserves scratch"
        );
        let error = result.expect_err("busy cleanup returns an error");
        if invalid_history {
            let RuntimeError::ControlledStageFailures {
                operation: Some(operation),
                cleanup: Some(cleanup),
                ..
            } = error
            else {
                panic!("history validation and cleanup errors must both remain");
            };
            assert!(operation.to_string().contains("duplicated"));
            assert!(
                cleanup
                    .to_string()
                    .contains("history validation scratch is active")
            );
        } else {
            assert!(
                error
                    .to_string()
                    .contains("history validation scratch is active")
            );
        }
        assert_eq!(
            file_tree_bytes(&conversation),
            durable_before,
            "cleanup contention preserves durable Run and history bytes"
        );
        let scratch = fs::read_dir(&root)
            .expect("scratch root reads")
            .map(|entry| entry.expect("scratch entry reads").path())
            .find(|path| path.is_dir())
            .expect("marked scratch remains for stale recovery");
        assert!(scratch.join("marker.json").is_file());
        let lease = fs::File::options()
            .read(true)
            .write(true)
            .open(scratch.join("lease"))
            .expect("per-command lease remains");
        lease
            .try_lock()
            .expect("failed cleanup releases the owned lease");
        drop(lease);
        if invalid_history {
            write_history_records(&workspace, "review", &records[..1]);
        }
        read_conversation_history(&workspace, "review")
            .expect("later retry reclaims scratch after the peer releases");
        assert!(!scratch.exists());
        assert_history_validation_scratch_is_empty(&workspace);
    }
}

fn rewrite_marker(stale: &Path, edit: fn(&mut serde_json::Value)) {
    let path = stale.join("marker.json");
    let mut marker = serde_json::from_slice::<serde_json::Value>(
        &fs::read(&path).expect("scratch marker reads"),
    )
    .expect("scratch marker parses");
    edit(&mut marker);
    let foreign = format!(
        "{}\n",
        serde_json::to_string(&marker).expect("foreign marker serializes")
    );
    fs::write(&path, foreign).expect("foreign marker writes");
}

#[test]
fn conversation_history_preserves_unsafe_stale_scratch_unchanged() {
    type Corruption = fn(&Path);
    let cases: [(&str, Corruption, &str); 6] = [
        (
            "foreign-marker-identity",
            |stale| {
                rewrite_marker(stale, |marker| {
                    let inode = marker["inode"]
                        .as_u64()
                        .expect("scratch marker inode is an unsigned integer");
                    marker["inode"] = serde_json::json!(inode ^ 1);
                })
            },
            "scratch identity is invalid",
        ),
        (
            "foreign-marker-schema",
            |stale| {
                rewrite_marker(stale, |marker| {
                    marker["schema"] = serde_json::json!("foreign-history-index-schema-v0");
                })
            },
            "scratch marker schema is invalid",
        ),
        (
            "foreign-member",
            |stale| {
                fs::write(stale.join("foreign.bin"), b"foreign scratch bytes")
                    .expect("foreign scratch member writes");
            },
            "scratch contains foreign bytes",
        ),
        (
            "invalid-utf8-marker",
            |stale| {
                fs::write(stale.join("marker.json"), [0xff, b'\n'])
                    .expect("malformed marker writes");
            },
            "scratch marker is not UTF-8",
        ),
        (
            "missing-lf-marker",
            |stale| {
                let path = stale.join("marker.json");
                let mut marker = fs::read(&path).expect("scratch marker reads");
                assert_eq!(marker.pop(), Some(b'\n'));
                fs::write(&path, marker).expect("malformed marker writes");
            },
            "scratch marker framing is invalid",
        ),
        (
            "invalid-json-marker",
            |stale| {
                fs::write(stale.join("marker.json"), b"{}\n").expect("malformed marker writes");
            },
            "scratch marker is invalid",
        ),
    ];

    for (name, corrupt, expected) in cases {
        let (workspace, stale) =
            stale_history_validation_scratch(&format!("conversation-history-unsafe-stale-{name}"));
        corrupt(&stale);
        let before = file_tree_bytes(&stale);

        let error = read_conversation_history(&workspace, "review")
            .expect_err("unsafe stale scratch must fail closed");
        assert!(error.to_string().contains(expected), "{name}: {error}");
        assert!(stale.is_dir(), "{name}");
        assert_eq!(
            file_tree_bytes(&stale),
            before,
            "{name}: unsafe scratch is preserved byte for byte"
        );
    }
}

#[test]
fn conversation_history_fails_space_admission_before_continuation_reservation() {
    let workspace = empty_workspace("conversation-history-space-admission");
    create_terminal_review_run(&workspace);
    write_history_records(&workspace, "review", [entry("root", None, "review-1", 1)]);
    set_history_index_available_space_for_test(Some(0));
    let result = reserve_conversation_continuation(&workspace, "review", None);
    set_history_index_available_space_for_test(None);

    let error = match result {
        Ok(reservation) => {
            reservation
                .release()
                .expect("unexpected reservation releases");
            panic!("insufficient scratch space must fail before reservation")
        }
        Err(error) => error,
    };
    assert!(error.to_string().contains("insufficient space"));
    assert_eq!(
        fs::read_dir(crate::tests::helpers::workspace_session_dir(&workspace).join("review/runs"))
            .expect("run directory reads")
            .count(),
        1
    );
}

#[test]
fn conversation_history_cleans_stale_scratch_and_preserves_a_replacement() {
    let (workspace, stale) = stale_history_validation_scratch("conversation-history-stale-cleanup");
    read_conversation_history(&workspace, "review").expect("stale scratch is recovered");
    assert!(!stale.exists());
    assert_history_validation_scratch_is_empty(&workspace);

    let replaced = abandon_history_index_scratch_for_test(&workspace, "review")
        .expect("second crash-stale scratch is created");
    fs::remove_dir_all(&replaced).expect("stale identity is removed by the fixture");
    fs::write(&replaced, b"foreign replacement").expect("replacement bytes write");
    let error = read_conversation_history(&workspace, "review")
        .expect_err("a replaced stale scratch identity must fail closed");
    assert!(error.to_string().contains("scratch"));
    assert_eq!(
        fs::read(&replaced).expect("replacement remains"),
        b"foreign replacement"
    );
}
