use super::super::deadlines::{
    assert_pending, block_on_paused_network, expect_ready, send_scripted_http_bytes,
    settle_pending, spawn_scripted_http_server,
};
use crate::runtime::deadlines::{HttpDeadlines, RESPONSES_HTTP_DEADLINES, build_http_client};
use crate::runtime::endpoint_credential::EndpointCredential;
use crate::runtime::error::ProviderFailureKind;
use crate::runtime::oauth_credential::CredentialRecord;
use crate::runtime::openai_codex::{
    ProviderTurn, ResponsesAuth, request_responses_with_client_async,
};
use crate::runtime::productive::{OpenAiCodexProvider, ProductiveProvider, ProviderCredential};
use crate::runtime::responses::{MAX_RESPONSES_DECODED_STREAM_BYTES, MAX_RESPONSES_LINE_BYTES};
use crate::runtime::types::RuntimeError;
use crate::tests::oauth_credential::credential_record;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::Duration;

fn read_request_head(stream: &mut impl Read) -> String {
    const MAX_HEAD_BYTES: usize = 64 * 1024;
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    while !buffer.windows(4).any(|window| window == b"\r\n\r\n") {
        let read = stream.read(&mut chunk).expect("request head reads");
        assert!(read > 0, "request ends before its head");
        buffer.extend_from_slice(&chunk[..read]);
        assert!(buffer.len() <= MAX_HEAD_BYTES, "request head is bounded");
    }
    String::from_utf8(buffer).expect("request head is UTF-8")
}

fn write_sse_response(stream: &mut impl Write, body: &str) {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
    .expect("response writes");
}

fn fixture_credential() -> CredentialRecord {
    credential_record("access-fixture", "refresh-fixture", 1, "account-fixture")
}

fn subscription_turn(base_url: &str) -> Result<ProviderTurn, RuntimeError> {
    OpenAiCodexProvider::default().turn_at(
        &format!("{base_url}/responses"),
        &fixture_credential(),
        &serde_json::json!({"model":"fixture"}),
    )
}

fn endpoint_turn(base_url: &str) -> Result<ProviderTurn, RuntimeError> {
    let credential = ProviderCredential::OpenAiCompatible(
        EndpointCredential::new(base_url, "sk-endpoint-fixture")
            .expect("fixture endpoint is valid"),
    );
    OpenAiCodexProvider::default().turn(&credential, &serde_json::json!({"model":"fixture"}))
}

fn spawn_endpoint(
    status_line: &'static str,
    extra_headers: &'static str,
    body: &'static str,
) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("fake endpoint binds");
    let base_url = format!(
        "http://{}/v1",
        listener.local_addr().expect("fake endpoint address")
    );
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("one endpoint request");
        let head = read_request_head(&mut stream);
        write!(
            stream,
            "{status_line}\r\nContent-Type: text/event-stream\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .expect("endpoint reply writes");
        head
    });
    (base_url, server)
}

#[test]
fn productive_http_dispatch_uses_the_pinned_headers_and_no_retry() {
    let credential = fixture_credential();
    let access = credential.access.clone();
    let listener = TcpListener::bind("127.0.0.1:0").expect("fake provider binds");
    let endpoint = format!(
        "http://localhost:{}/responses",
        listener.local_addr().unwrap().port()
    );
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("one provider request");
        let request = read_request_head(&mut stream);
        assert!(request.starts_with("POST /responses HTTP/1.1\r\n"));
        let lower = request.to_ascii_lowercase();
        assert!(lower.contains(&format!(
            "authorization: bearer {}\r\n",
            access.to_ascii_lowercase()
        )));
        assert!(lower.contains("chatgpt-account-id: account-fixture\r\n"));
        assert!(lower.contains("originator: flow-agent\r\n"));
        assert!(lower.contains(&format!(
            "user-agent: flow-agent/{}\r\n",
            env!("CARGO_PKG_VERSION")
        )));
        assert!(lower.contains("accept: text/event-stream\r\n"));
        assert!(!lower.contains("x-openai-fedramp:"));
        let body = concat!(
            "data:{\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\"}}\n\n",
            "data:{\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n",
            "data:{\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\"}}\n\n",
            "data:[DONE]\n\n"
        );
        write_sse_response(&mut stream, body);
    });
    let turn = OpenAiCodexProvider::default()
        .turn_at(
            &endpoint,
            &credential,
            &serde_json::json!({"model":"fixture"}),
        )
        .expect("one request completes");
    assert_eq!(turn.output_text, "ok");
    server.join().expect("fake provider completes");
}

#[test]
fn productive_http_dispatch_enforces_the_decoded_stream_budget() {
    const EVENT_BYTES: usize = 260_000;
    const JSON_OVERHEAD: usize = r#"{"padding":""}"#.len();
    let event = format!(
        "data:{{\"padding\":\"{}\"}}\n\n",
        "x".repeat(EVENT_BYTES - JSON_OVERHEAD)
    );
    assert!(event.len() - 2 <= MAX_RESPONSES_LINE_BYTES);
    let event_count = MAX_RESPONSES_DECODED_STREAM_BYTES / EVENT_BYTES + 1;
    let content_length = event.len() * event_count;

    let listener = TcpListener::bind("127.0.0.1:0").expect("fake provider binds");
    let endpoint = format!("http://{}/responses", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("one provider request");
        let mut request = [0_u8; 4096];
        assert!(stream.read(&mut request).expect("request reads") > 0);
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {content_length}\r\nConnection: close\r\n\r\n"
        )
        .expect("response headers write");
        for _ in 0..event_count {
            stream.write_all(event.as_bytes()).expect("event writes");
        }
    });

    let error = OpenAiCodexProvider::default()
        .turn_at(&endpoint, &fixture_credential(), &serde_json::json!({}))
        .expect_err("aggregate decoded stream is bounded");
    assert!(
        error.to_string().contains("decoded response stream"),
        "{error}"
    );
    server.join().expect("fake provider completes");
}

#[test]
fn subscription_provider_errors_never_echo_the_access_token() {
    let access = fixture_credential().access;
    let replies = [
        (
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json",
            format!("{{\"error\":{{\"message\":\"Rejected bearer {access}\"}}}}"),
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream",
            format!(
                "data:{{\"type\":\"response.failed\",\"response\":{{\"id\":\"resp_1\",\"error\":{{\"message\":\"Rejected bearer {access}\"}}}}}}\n\ndata:[DONE]\n\n"
            ),
        ),
    ];
    for (status_and_type, body) in replies {
        let listener = TcpListener::bind("127.0.0.1:0").expect("fake provider binds");
        let endpoint = format!("http://{}/responses", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("one provider request");
            let mut request = [0_u8; 4096];
            assert!(stream.read(&mut request).expect("request reads") > 0);
            write!(
                stream,
                "{status_and_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .expect("provider reply writes");
        });
        let error = OpenAiCodexProvider::default()
            .turn_at(&endpoint, &fixture_credential(), &serde_json::json!({}))
            .expect_err("provider failure is reported");
        assert!(!error.to_string().contains(&access), "{error}");
        server.join().expect("fake provider completes");
    }
}

#[test]
fn subscription_stream_without_its_sentinel_or_terminal_event_is_uncertain() {
    for (body, detail) in [
        (
            concat!(
                "data:{\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\"}}\n\n",
                "data:{\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\"}}\n\n",
            ),
            "terminal sentinel",
        ),
        (
            concat!(
                "data:{\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\"}}\n\n",
                "data:[DONE]\n\n",
            ),
            "terminal event",
        ),
    ] {
        let (base_url, server) = spawn_endpoint("HTTP/1.1 200 OK", "", body);
        let error = subscription_turn(&base_url).expect_err("an incomplete stream fails");
        let failure = error
            .provider_failure()
            .expect("missing terminal evidence is a provider outcome");
        assert!(
            matches!(failure.kind(), ProviderFailureKind::Uncertain),
            "{detail}"
        );
        assert!(failure.message().contains(detail), "{}", failure.message());
        server.join().expect("fake endpoint completes");
    }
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
fn endpoint_dispatch_sends_only_the_key_to_the_responses_path() {
    let (base_url, server) = spawn_endpoint(
        "HTTP/1.1 200 OK",
        "",
        concat!(
            "data:{\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\"}}\n\n",
            "data:{\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n",
            "data:{\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\"}}\n\n",
        ),
    );
    let turn = endpoint_turn(&base_url).expect("endpoint request completes");
    assert_eq!(turn.output_text, "ok");
    let head = server
        .join()
        .expect("fake endpoint completes")
        .to_ascii_lowercase();
    assert!(
        head.starts_with("post /v1/responses http/1.1\r\n"),
        "{head}"
    );
    assert!(
        head.contains("authorization: bearer sk-endpoint-fixture\r\n"),
        "{head}"
    );
    for subscription_header in ["chatgpt-account-id:", "originator:", "x-openai-fedramp:"] {
        assert!(!head.contains(subscription_header), "{head}");
    }
}

#[test]
fn endpoint_terminal_failure_events_end_the_attempt_redacted() {
    for (body, message) in [
        (
            "data:{\"type\":\"response.failed\",\"response\":{\"id\":\"resp_1\",\"error\":{\"message\":\"quota exhausted\"}}}\n\n",
            "quota exhausted",
        ),
        (
            concat!(
                "data:{\"type\":\"response.failed\",\"response\":{\"id\":\"resp_1\",\"error\":{\"message\":\"quota exhausted\"}}}\n\n",
                "data: not json at all\n\n",
            ),
            "quota exhausted",
        ),
        (
            "data:{\"type\":\"response.failed\",\"response\":{\"id\":\"resp_1\",\"error\":{\"message\":\"bad key sk-endpoint-fixture\"}}}\n\n",
            "bad key <redacted>",
        ),
    ] {
        let (base_url, server) = spawn_endpoint("HTTP/1.1 200 OK", "", body);
        let error = endpoint_turn(&base_url).expect_err("failed terminal event fails the attempt");
        let failure = error
            .provider_failure()
            .expect("failure is a provider outcome");
        assert!(failure.is_definitive(), "{message}");
        assert_eq!(failure.message(), message);
        assert!(!error.to_string().contains("sk-endpoint-fixture"));
        server.join().expect("fake endpoint completes");
    }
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
