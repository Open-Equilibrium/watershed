use super::*;
use meta_harness_core::{Outgoing, ReviewComment};

fn comment(text: String, diff: String) -> ReviewComment {
    ReviewComment {
        section_id: "turn:1".to_owned(),
        section_title: "Turn 1".to_owned(),
        file_path: "src/app.rs".to_owned(),
        start_index: 2,
        end_index: 3,
        range_label: "+3 to +4".to_owned(),
        text,
        diff,
        fence_language: Some("diff".to_owned()),
    }
}

async fn sent(
    thread: &remote::Thread,
    prompt: &str,
    comment: ReviewComment,
    turns: usize,
) -> serde_json::Value {
    thread
        .send_with(
            prompt,
            false,
            Outgoing {
                review_comments: vec![comment],
                ..Outgoing::default()
            },
        )
        .await
        .unwrap();
    wait(thread, completed(turns)).await;
    let record = thread.record().await.unwrap();
    record["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["text"].as_str().is_some_and(|t| t.contains(prompt)))
        .cloned()
        .expect("T3 stores the message")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_review_comment_rides_the_message_as_t3_stores_its_record_even_when_over_long() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("Read the diff", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;

    let short = comment(
        "Rename this.".to_owned(),
        "+let a = 1;\n+let b = 2;".to_owned(),
    );
    let message = sent(&thread, "Please fix it", short.clone(), 2).await;
    let records = message["context"]["records"].as_array().unwrap();
    assert_eq!(
        records.len(),
        1,
        "T3 keeps the review comment with the message"
    );
    let stored = &records[0];
    assert_eq!(stored["kind"], "review-comment");
    assert_eq!(stored["label"], "app.rs +3 to +4");
    assert_eq!(stored["filePath"], "src/app.rs");
    assert_eq!(stored["startIndex"], 2);
    assert_eq!(stored["endIndex"], 3);
    assert_eq!(stored["diff"], short.diff);
    assert_eq!(stored["text"], short.text);
    assert_eq!(stored["fenceLanguage"], "diff");
    let reference = format!(
        "(t3-context://v1/review-comment/{})",
        stored["contextId"].as_str().unwrap()
    );
    assert!(
        message["text"].as_str().unwrap().contains(&reference),
        "the message text carries the reference T3 resolves"
    );

    let long = comment("Rename this. ".repeat(2_000), "+let a = 1;\n".repeat(4_000));
    let message = sent(&thread, "Please fix that too", long, 3).await;
    assert_eq!(
        message["context"]["records"].as_array().unwrap().len(),
        1,
        "T3 keeps the over-long review comment with the message"
    );
    service.stop().await;
}
