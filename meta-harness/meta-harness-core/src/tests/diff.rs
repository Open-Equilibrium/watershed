use serde_json::{Value, json};

use super::fake_t3::ok;
use super::git::{Reply, checkout};
use super::thread::{follow_answering, projection, run};
use crate::diff::known_files;
use crate::{DiffFile, DiffSource, FileChange, FilePatch};

const PREVIEW: &str = "review.getDiffPreview";

fn file(path: &str, change: FileChange, added: u32, removed: u32) -> DiffFile {
    DiffFile {
        path: path.to_owned(),
        previous_path: None,
        change,
        added,
        removed,
    }
}

fn source(fields: Value) -> Reply {
    Reply::Value(json!({"sources": [fields]}))
}

#[test]
fn a_diff_splits_into_its_files_with_status_and_line_counts() {
    let diff = "\
diff --git a/added.txt b/added.txt
new file mode 100644
--- /dev/null
+++ b/added.txt
@@ -0,0 +1,2 @@
+one
+two
diff --git a/gone.txt b/gone.txt
deleted file mode 100644
--- a/gone.txt
+++ /dev/null
@@ -1 +0,0 @@
-bye
diff --git a/old.txt b/new.txt
similarity index 80%
rename from old.txt
rename to new.txt
--- a/old.txt
+++ b/new.txt
@@ -1,2 +1,2 @@
 keep
-was
+is
diff --git a/lib.rs b/lib.rs
--- a/lib.rs
+++ b/lib.rs
@@ -1 +1 @@
--- a
+++ b
diff --git a/fix.patch b/fix.patch
new file mode 100644
--- /dev/null
+++ b/fix.patch
@@ -0,0 +1 @@
+diff --git a/src/x.rs b/src/x.rs
diff --git \"a/caf\\303\\251 \\\"q\\\"\\t.txt\" \"b/caf\\303\\251 \\\"q\\\"\\t.txt\"
Binary files differ
";
    let files = known_files(diff);
    let renamed = DiffFile {
        previous_path: Some("old.txt".to_owned()),
        ..file("new.txt", FileChange::Renamed, 1, 1)
    };
    assert_eq!(
        files
            .iter()
            .map(|(file, _)| file.clone())
            .collect::<Vec<_>>(),
        [
            file("added.txt", FileChange::Added, 2, 0),
            file("gone.txt", FileChange::Deleted, 0, 1),
            renamed,
            file("lib.rs", FileChange::Modified, 1, 1),
            file("fix.patch", FileChange::Added, 1, 0),
            file("café \"q\"\t.txt", FileChange::Modified, 0, 0),
        ]
    );
    assert!(
        files[2]
            .1
            .text
            .starts_with("diff --git a/old.txt b/new.txt\n")
    );
    assert!(files[2].1.text.ends_with("+is\n"));
    let mnemonic = known_files("diff --git i/src/m.rs w/src/m.rs\n");
    assert_eq!(mnemonic[0].0.path, "src/m.rs");
    let halved = known_files("diff --git a/a.rs b/a.rs\n+x\ndiff --git a/b.rs b/b\n\n[truncated]");
    assert_eq!(halved.len(), 1);
}

#[tokio::test]
async fn a_cut_list_is_read_until_it_settles_and_says_that_it_is_incomplete() {
    let cut = |diff: &str| source(json!({"diff": format!("{diff}\n[truncated]")}));
    let new = "diff --git a/a.rs b/a.rs\n+x\n";
    let old = format!("{new}diff --git a/gone.rs b/gone.rs\n+y\n");
    let tracked = source(json!({"files": [{"path": "a.rs", "changeType": "change"}]}));
    let (_fake, git) = checkout(vec![
        (PREVIEW, cut(&old)),
        (PREVIEW, tracked.clone()),
        (PREVIEW, cut(new)),
        (PREVIEW, tracked),
        (PREVIEW, cut(new)),
    ])
    .await;
    let listed = git.diff_files(&DiffSource::WorkingTree, false).await;
    let listed = listed.unwrap();
    let paths: Vec<_> = listed.files.iter().map(|file| &*file.path).collect();
    assert_eq!((paths, listed.incomplete), (vec!["a.rs"], true));
}

#[tokio::test]
async fn a_cut_turn_diff_still_lists_every_changed_file_and_is_read_once() {
    let records = thread_records(json!([{"path": "b.rs", "kind": "deleted"}]));
    let (fake, thread) = follow_answering(records, 1, |_, _, id| {
        vec![ok(
            id,
            json!({"diff": "diff --git a/a.rs b/a.rs\n+x\n\n[truncated]"}),
        )]
    })
    .await;
    let diff = thread.diff(2, 2, false).await.unwrap();
    let paths: Vec<_> = diff.sections[0]
        .files
        .iter()
        .map(|file| &*file.path)
        .collect();
    assert_eq!(paths, ["a.rs", "b.rs"]);
    assert!(thread.file_patch(2, 2, "b.rs", false).await.unwrap().cut);
    assert_eq!(fake.payloads("orchestration.getTurnDiff").len(), 1);
}

#[tokio::test]
async fn a_name_that_is_not_utf_8_is_listed_but_its_changes_are_refused() {
    let diff = "diff --git \"a/caf\\351\" \"b/caf\\351\"\n+x\n";
    let (fake, git) = checkout(Vec::new()).await;
    let (_t3, thread) = follow_answering(thread_records(json!([])), 1, move |_, _, id| {
        vec![ok(id, json!({"diff": diff}))]
    })
    .await;
    let listed = thread.diff(2, 2, false).await.unwrap();
    let file = &listed.sections[0].files[0];
    assert_eq!(file.path, "caf\u{FFFD}");
    let refused = [
        thread.file_patch(2, 2, &file.path, false).await,
        git.file_patch(&DiffSource::WorkingTree, file, false).await,
    ];
    for refused in refused {
        assert!(refused.unwrap_err().contains("not valid UTF-8"));
    }
    assert!(fake.payloads(PREVIEW).is_empty());
}

#[tokio::test]
async fn a_diff_lists_its_files_without_their_text_and_reads_one_file_when_asked() {
    let base = "a".repeat(40);
    let (fake, git) = checkout(vec![
        (
            PREVIEW,
            source(json!({"diff": "", "mergeBase": base, "files": [
                {"path": "big.rs", "previousPath": null, "changeType": "change", "additions": 9000, "deletions": 1},
                {"path": "b.rs", "previousPath": "a.rs", "changeType": "rename-pure", "additions": 0, "deletions": 0},
            ]})),
        ),
        (
            PREVIEW,
            source(json!({"diff": "diff --git a/big.rs b/big.rs\n@@ -1 +1 @@\n+x\n\n[truncated]", "truncated": true})),
        ),
    ])
    .await;
    let mut asked = DiffSource::Branch {
        base: Some("main".to_owned()),
        merge_base: None,
    };
    let listed = git.diff_files(&asked, true).await.unwrap();
    let renamed = DiffFile {
        previous_path: Some("a.rs".to_owned()),
        ..file("b.rs", FileChange::Renamed, 0, 0)
    };
    assert_eq!(
        listed.files,
        [file("big.rs", FileChange::Modified, 9000, 1), renamed]
    );
    assert!(!listed.incomplete);

    if let DiffSource::Branch { merge_base, .. } = &mut asked {
        *merge_base = listed.merge_base;
    }
    let patch = git
        .file_patch(&asked, &listed.files[0], true)
        .await
        .unwrap();
    assert_eq!(
        patch,
        FilePatch {
            text: "diff --git a/big.rs b/big.rs\n@@ -1 +1 @@\n+x".to_owned(),
            cut: true
        }
    );
    let sent = fake.payloads(PREVIEW);
    let whole = json!({"cwd": "/repo", "sourceKind": "branch-range", "baseRef": "main",
        "ignoreWhitespace": true});
    let with = |name: &str, value: Value| {
        let mut fields = whole.clone();
        fields[name] = value;
        fields
    };
    assert_eq!(sent[0], with("metadataOnly", json!(true)));
    let mut one = with(
        "file",
        json!({"path": "big.rs", "previousPath": null, "sourceKind": "branch-range",
            "changeType": "change"}),
    );
    one["mergeBase"] = json!(base);
    assert_eq!(sent[1], one);
    let option = DiffSource::Commit("--output=x".to_owned());
    assert!(git.diff_files(&option, false).await.is_err());
}

fn thread_records(files: Value) -> Value {
    let ended = |scope: &str, turn: u64, files: Value| {
        json!({"id": format!("{scope}-{turn}"), "scopeId": scope, "runId": format!("run-{turn}"),
            "appRunOrdinal": if scope == "root" { json!(turn) } else { Value::Null },
            "ordinalWithinScope": turn, "status": "ready", "files": files})
    };
    projection(json!({
        "runs": [run("run-1", 1, "completed", "m1"), run("run-2", 2, "completed", "m2")],
        "checkpointScopes": [
            {"id": "root", "cwd": "/repo"},
            {"id": "api", "cwd": "/repo/api", "repositoryPath": "/repo/api", "label": "api"}
        ],
        "checkpoints": [
            ended("root", 1, json!([{"path": "early.rs", "kind": "modified"}])),
            ended("root", 2, files),
            ended("api", 2, json!([{"path": "late.rs", "kind": "added", "additions": 3}])),
        ]
    }))
}
