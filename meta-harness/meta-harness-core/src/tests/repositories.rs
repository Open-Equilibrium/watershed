use serde_json::json;

use super::fake_t3::{chunk, ok};
use super::thread::{follow_answering, projection};

#[tokio::test]
async fn a_thread_reports_its_other_checkouts_in_last_change_order_and_its_own_scripts() {
    let records = projection(json!({
        "checkpointScopes":[
            {"id":"root","cwd":"/p"},
            {"id":"api","cwd":"/p/api","repositoryPath":"/p/api","label":"api"},
            {"id":"web","cwd":"/p/web","repositoryPath":"/p/web"},
            {"id":"own","cwd":"/repo","repositoryPath":"/repo","label":"own"}
        ],
        "checkpoints":[
            {"scopeId":"api","runId":"r1","ordinalWithinScope":1},
            {"scopeId":"api","runId":null,"ordinalWithinScope":9},
            {"scopeId":"web","runId":"r1","ordinalWithinScope":2}
        ]
    }));
    let (fake,thread)=follow_answering(records,1,|tag,_,id|match tag {
        "vcs.refreshStatus"=>vec![ok(id,json!({"isRepo":true,"refName":"main",
            "workingTree":{"files":[{"path":"index.html"}],"insertions":2,"deletions":1}}))],
        "orchestration.subscribeShell"=>vec![chunk(id,vec![json!({"snapshot":{
            "threads":[{"id":"thread-1","projectId":"p"}],
            "projects":[{"id":"p","scripts":[{"id":"dev","name":"Dev server","command":"pnpm dev"}]}]
        }})])],
        "server.getConfig"=>vec![ok(id,json!({"settings":{"defaultProjectScripts":[{"id":"other","name":"Other"}]}}))],
        "orchestration.subscribePromptSuggestion"|"subscribeWorktreeSetup"=>vec![ok(id,json!({}))],
        _=>panic!("unexpected request {tag}"),
    }).await;
    let repos = thread.repositories().await.unwrap();
    assert_eq!(
        fake.payloads("vcs.refreshStatus"),
        [json!({"cwd":"/p/web"}), json!({"cwd":"/p/api"})]
    );
    assert_eq!(repos.len(), 2);
    for (row, name) in repos.iter().zip(["web", "api"]) {
        assert_eq!(row.name, name);
        assert_eq!(row.cwd, format!("/p/{name}"));
        assert_eq!(row.repository_path, row.cwd);
        assert_eq!(row.branch.as_deref(), Some("main"));
        assert_eq!(
            (row.changed_files, row.insertions, row.deletions),
            (1, 2, 1)
        );
    }
    thread
        .repository_git("/p/api")
        .unwrap()
        .status()
        .await
        .unwrap();
    assert_eq!(
        fake.payloads("vcs.refreshStatus")[2],
        json!({"cwd":"/p/api"})
    );
    for other in ["/p/other", "/repo"] {
        assert!(thread.repository_git(other).is_err(), "{other}");
    }
    assert_eq!(
        json!(thread.project_scripts().await.unwrap()),
        json!([
            {"id":"dev","name":"Dev server","icon":"play","command":"pnpm dev"}
        ])
    );
}
