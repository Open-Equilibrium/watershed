use super::super::deadlines::{
    assert_pending, block_on_paused_network, expect_ready, send_scripted_http_bytes,
    settle_pending, spawn_scripted_http_server,
};
use crate::runtime::deadlines::{HttpDeadlines, RESPONSES_HTTP_DEADLINES, build_http_client};
use crate::runtime::oauth_credential::CredentialRecord;
use crate::runtime::openai_codex::{
    ProviderTurn, ResponsesAuth, request_responses_with_client_async,
};
use crate::runtime::productive::OpenAiCodexProvider;
use crate::runtime::types::RuntimeError;
use crate::tests::oauth_credential::credential_record;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

fn fixture_credential() -> CredentialRecord {
    credential_record("access-fixture", "refresh-fixture", 1, "account-fixture")
}

#[test]
fn definitive_http_failure_reports_status_and_bounded_provider_message() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("fake provider binds");
    let endpoint = format!("http://{}/responses", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("one provider request");
        let mut request = [0_u8; 4096];
        assert!(stream.read(&mut request).expect("request reads") > 0);
        let body = serde_json::json!({"error":{"message":"x".repeat(4_100)}}).to_string();
        write!(
            stream,
            "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .expect("provider error writes");
    });

    let error = OpenAiCodexProvider::default()
        .turn_at(&endpoint, &fixture_credential(), &serde_json::json!({}))
        .expect_err("provider rejection is definitive");
    let message = error.to_string();
    let provider_message = message
        .strip_prefix("provider_error (HTTP 429): ")
        .expect("stable provider error and HTTP status");
    assert_eq!(provider_message.chars().count(), 4_000);
    assert!(provider_message.chars().all(|character| character == 'x'));
    server.join().expect("fake provider completes");
}

fn paused_responses_request(
    client: reqwest::Client,
    endpoint: String,
) -> tokio::task::JoinHandle<Result<ProviderTurn, RuntimeError>> {
    tokio::spawn(async move {
        let cancelled = AtomicBool::new(false);
        request_responses_with_client_async(
            client,
            &endpoint,
            ResponsesAuth::Subscription(&fixture_credential()),
            &serde_json::json!({}),
            RESPONSES_HTTP_DEADLINES,
            &cancelled,
        )
        .await
    })
}

#[test]
fn responses_header_deadline() {
    assert_eq!(RESPONSES_HTTP_DEADLINES.header, Duration::from_secs(30));
    let (endpoint, connected, writes, _written, server) = spawn_scripted_http_server("/responses");
    block_on_paused_network(async {
        let client = build_http_client(HttpDeadlines {
            read: RESPONSES_HTTP_DEADLINES.read + Duration::from_secs(1),
            overall: RESPONSES_HTTP_DEADLINES.overall + Duration::from_secs(1),
            ..RESPONSES_HTTP_DEADLINES
        })
        .expect("Responses client builds");
        let request = paused_responses_request(client, endpoint);
        settle_pending(&request).await;
        connected
            .recv_timeout(Duration::from_secs(2))
            .expect("provider request connects");
        settle_pending(&request).await;
        tokio::time::advance(RESPONSES_HTTP_DEADLINES.header - Duration::from_nanos(1)).await;
        assert_pending(&request).await;
        tokio::time::advance(Duration::from_nanos(1)).await;
        let error = expect_ready(request)
            .await
            .expect_err("missing headers time out");
        assert!(
            error
                .to_string()
                .contains("Responses header deadline elapsed")
        );
    });
    drop(writes);
    server.join().expect("fake provider completes");
}

#[test]
fn responses_idle_deadline() {
    assert_eq!(RESPONSES_HTTP_DEADLINES.read, Duration::from_secs(120));
    let (endpoint, connected, writes, written, server) = spawn_scripted_http_server("/responses");
    block_on_paused_network(async {
        let client = build_http_client(HttpDeadlines {
            read: RESPONSES_HTTP_DEADLINES.read + Duration::from_secs(1),
            overall: RESPONSES_HTTP_DEADLINES.overall + Duration::from_secs(1),
            ..RESPONSES_HTTP_DEADLINES
        })
        .expect("Responses client builds");
        let request = paused_responses_request(client, endpoint);
        assert_pending(&request).await;
        connected
            .recv_timeout(Duration::from_secs(2))
            .expect("provider request connects");
        settle_pending(&request).await;
        send_scripted_http_bytes(
            &writes,
            &written,
            concat!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n",
                "Connection: close\r\n\r\n",
                "data:{\"type\":\"response.created\",\"response\":{\"id\":\"one\"}}\n\n"
            ),
        );
        settle_pending(&request).await;
        tokio::time::advance(RESPONSES_HTTP_DEADLINES.read - Duration::from_nanos(1)).await;
        assert_pending(&request).await;
        tokio::time::advance(Duration::from_nanos(1)).await;
        let error = expect_ready(request)
            .await
            .expect_err("idle stream times out");
        assert!(error.to_string().contains("Responses stream failed"));
    });
    drop(writes);
    server.join().expect("fake provider completes");
}

#[test]
fn responses_overall_deadline() {
    assert_eq!(
        RESPONSES_HTTP_DEADLINES.overall,
        Duration::from_secs(30 * 60)
    );
    let (endpoint, connected, writes, written, server) = spawn_scripted_http_server("/responses");
    block_on_paused_network(async {
        let client = build_http_client(RESPONSES_HTTP_DEADLINES).expect("Responses client builds");
        let request = paused_responses_request(client, endpoint);
        assert_pending(&request).await;
        connected
            .recv_timeout(Duration::from_secs(2))
            .expect("provider request connects");
        settle_pending(&request).await;
        send_scripted_http_bytes(
            &writes,
            &written,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        );
        settle_pending(&request).await;
        for _ in 0..17 {
            tokio::time::advance(Duration::from_secs(100)).await;
            send_scripted_http_bytes(&writes, &written, ": progress\n\n");
            settle_pending(&request).await;
        }
        tokio::time::advance(Duration::from_secs(100) - Duration::from_nanos(1)).await;
        assert_pending(&request).await;
        tokio::time::advance(Duration::from_nanos(1)).await;
        let error = expect_ready(request)
            .await
            .expect_err("progressing stream reaches its overall deadline");
        assert!(error.to_string().contains("Responses stream failed"));
    });
    drop(writes);
    server.join().expect("fake provider completes");
}
