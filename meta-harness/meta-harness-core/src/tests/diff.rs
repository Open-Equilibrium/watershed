use serde_json::{Value, json};

use super::fake_t3::ok;
use super::git::{Reply, checkout};
use super::thread::{follow_answering, projection, run};
use crate::diff::split;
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
    let files = split(diff);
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
    assert!(files[2].1.starts_with("diff --git a/old.txt b/new.txt\n"));
    assert!(files[2].1.ends_with("+is\n"));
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

#[tokio::test]
async fn a_list_t3_cuts_keeps_every_known_file_and_says_that_some_are_missing() {
    let (fake, git) = checkout(vec![
        (
            PREVIEW,
            source(json!({"truncated": true, "diff": "\
diff --git a/a.rs b/a.rs\n@@ -1 +1 @@\n+x\n\
diff --git a/new.rs b/new.rs\nnew file mode 100644\n@@ -0,0 +1 @@\n+y\n\n[truncated]"})),
        ),
        (
            PREVIEW,
            source(json!({"diff": "", "files": [
                {"path": "a.rs", "changeType": "change", "additions": 1, "deletions": 0},
                {"path": "z.rs", "changeType": "deleted", "additions": 0, "deletions": 4},
            ]})),
        ),
    ])
    .await;
    let listed = git
        .diff_files(&DiffSource::WorkingTree, false)
        .await
        .unwrap();
    let paths: Vec<_> = listed.files.iter().map(|file| &*file.path).collect();
    assert_eq!(paths, ["a.rs", "z.rs", "new.rs"]);
    assert!(listed.incomplete);
    assert_eq!(fake.payloads(PREVIEW)[1]["trackedOnly"], true);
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

const TURN_DIFF: &str = "orchestration.getTurnDiff";

#[tokio::test]
async fn the_files_of_a_turn_share_one_reading_of_its_diff() {
    let records = thread_records(json!([]));
    let (fake, thread) = follow_answering(records, 1, |tag, payload, id| {
        if tag != TURN_DIFF {
            return vec![ok(id, json!({}))];
        }
        let to = &payload["toTurnCount"];
        vec![ok(
            id,
            json!({"diff": format!("diff --git a/a.rs b/a.rs\n+{to}\ndiff --git a/b.rs b/b.rs\n+b\n"),
                "repositories": [{"name": "api", "repositoryPath": "/repo/api", "relativePath": "api",
                    "diff": "diff --git a/a.rs b/a.rs\n+api\n"}]}),
        )]
    })
    .await;
    let diff = thread.diff(2, 2, false).await.unwrap();
    let listed: Vec<_> = diff
        .sections
        .iter()
        .flat_map(|section| &section.files)
        .map(|file| &*file.path)
        .collect();
    assert_eq!(listed, ["a.rs", "b.rs", "api/a.rs"]);
    assert_eq!(
        (&*diff.sections[1].name, &*diff.sections[1].folder),
        ("api", "api")
    );
    assert!(!diff.incomplete);
    let of = async |turn, path, ignore| {
        let patch = thread.file_patch(turn, turn, path, ignore).await.unwrap();
        assert!(!patch.cut);
        patch.text
    };
    assert_eq!(of(2, "a.rs", false).await, "diff --git a/a.rs b/a.rs\n+2\n");
    assert!(of(2, "api/a.rs", false).await.ends_with("+api\n"));
    assert_eq!(of(2, "gone.rs", false).await, "");
    assert_eq!(fake.payloads(TURN_DIFF).len(), 1);
    assert!(of(1, "a.rs", false).await.ends_with("+1\n"));
    of(1, "a.rs", true).await;
    of(1, "b.rs", true).await;
    assert_eq!(fake.payloads(TURN_DIFF).len(), 3);
}

#[tokio::test]
async fn a_turn_diff_t3_cuts_still_lists_the_files_the_turn_changed() {
    let records = thread_records(json!([
        {"path": "a.rs", "kind": "modified", "additions": 900},
        {"path": "b.rs", "kind": "deleted", "deletions": 7}
    ]));
    let (_fake, thread) = follow_answering(records, 1, |_, _, id| {
        vec![ok(
            id,
            json!({"diff": "diff --git a/a.rs b/a.rs\n@@ -1 +1 @@\n+x\n\n[truncated]",
                "repositories": [{"name": "api", "repositoryPath": "/repo/api",
                    "relativePath": "api", "diff": "\n\n[truncated]"}]}),
        )]
    })
    .await;
    let diff = thread.diff(2, 2, false).await.unwrap();
    assert!(diff.incomplete);
    let files: Vec<_> = diff
        .sections
        .iter()
        .flat_map(|section| section.files.clone())
        .collect();
    assert_eq!(
        files,
        [
            file("a.rs", FileChange::Modified, 900, 0),
            file("b.rs", FileChange::Deleted, 0, 7),
            file("api/late.rs", FileChange::Added, 3, 0),
        ]
    );
    let cut = |text: &str| FilePatch {
        text: text.to_owned(),
        cut: true,
    };
    let patch = async |path| thread.file_patch(2, 2, path, false).await.unwrap();
    assert_eq!(
        patch("a.rs").await,
        cut("diff --git a/a.rs b/a.rs\n@@ -1 +1 @@\n+x")
    );
    assert_eq!(patch("api/late.rs").await, cut(""));
}
