use super::*;
use meta_harness_core::{ItemKind, PendingRequest, Request, Secret, SecretField, SecretRequest};

fn asked(snapshot: &Snapshot) -> (PendingRequest, SecretRequest) {
    let pending = snapshot.requests[0].clone();
    match &pending.request {
        Request::Secret(request) => (pending.clone(), request.clone()),
        other => panic!("not a secret request: {other:?}"),
    }
}

pub(super) fn reply(snapshot: &Snapshot) -> &str {
    snapshot
        .transcript
        .iter()
        .rfind(|item| item.kind == ItemKind::AssistantMessage)
        .map_or("", |item| item.text.as_str())
}

fn field(name: &str, label: &str, placeholder: Option<&str>, secret: bool) -> SecretField {
    SecretField {
        name: name.to_owned(),
        label: label.to_owned(),
        placeholder: placeholder.map(str::to_owned),
        secret,
        optional: false,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_secret_an_agent_asks_for_is_answered_or_declined() {
    let (_dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("secret", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    let (pending, request) = asked(&wait(&thread, |s| !s.requests.is_empty()).await);
    assert_eq!(
        request,
        SecretRequest {
            label: "API token".to_owned(),
            reason: "To call the API".to_owned(),
            url: None,
            file: false,
            fields: vec![field("", "API token", Some("tok_"), true)],
        }
    );
    let value = "fake-api-token";
    thread
        .answer_secret(
            &pending.id,
            vec![(String::new(), Secret::from(value.to_owned()))],
        )
        .await
        .unwrap();
    let answered = wait(&thread, completed(1)).await;
    assert!(answered.requests.is_empty());
    assert_eq!(reply(&answered), "saved");
    assert!(!thread.record().await.unwrap().to_string().contains(value));

    thread
        .send_with("secrets", false, Default::default())
        .await
        .unwrap();
    let (pending, request) = asked(&wait(&thread, |s| !s.requests.is_empty()).await);
    assert_eq!(
        (request.file, request.fields),
        (
            true,
            vec![
                field("user", "User", None, false),
                field("password", "Password", None, true),
                SecretField {
                    optional: true,
                    ..field("code", "Code", None, true)
                },
            ]
        )
    );
    thread.decline_secret(&pending.id).await.unwrap();
    let declined = wait(&thread, completed(2)).await;
    assert!(declined.requests.is_empty());
    assert_eq!(reply(&declined), "declined");

    thread
        .send_with("secrets", false, Default::default())
        .await
        .unwrap();
    let (pending, _) = asked(&wait(&thread, |s| !s.requests.is_empty()).await);
    let entered = [("user", "octocat"), ("password", value), ("code", "")];
    thread
        .answer_secret(
            &pending.id,
            entered
                .map(|(name, value)| (name.to_owned(), Secret::from(value.to_owned())))
                .to_vec(),
        )
        .await
        .unwrap();
    assert_eq!(reply(&wait(&thread, completed(3)).await), "saved");
}
