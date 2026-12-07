use super::{jwt_with_account, token_body, token_body_with_id};
use crate::runtime::{
    auth::{
        next_poll_interval, parse_device_authorization_body, parse_device_poll_body,
        parse_token_body, read_loopback_callback,
    },
    oauth_credential::{MAX_OAUTH_FIELD_BYTES, MAX_OAUTH_SECRET_BYTES},
};
use std::{
    io::Write,
    net::{TcpListener, TcpStream},
    thread,
};

fn assert_limit(
    label: &str,
    limit: usize,
    body: impl Fn(usize) -> Vec<u8>,
    accepts: impl Fn(&[u8]) -> bool,
) {
    assert!(accepts(&body(limit)), "{label} at its limit must parse");
    assert!(
        !accepts(&body(limit + 1)),
        "{label} one byte over its limit must be rejected"
    );
}

#[test]
fn oauth_access_and_id_jwt_token_field_budget() {
    let account_jwt = jwt_with_account("a");
    let tail = &account_jwt[account_jwt.find('.').expect("dot")..];
    assert_limit(
        "access token",
        MAX_OAUTH_SECRET_BYTES,
        |size| token_body_with_id(&"a".repeat(size), &account_jwt, "r", 1.into()),
        |body| parse_token_body(body, 0).is_ok(),
    );
    assert_limit(
        "ID token",
        MAX_OAUTH_SECRET_BYTES,
        |size| {
            let id = format!("{}{tail}", "h".repeat(size - tail.len()));
            token_body_with_id("access", &id, "r", 1.into())
        },
        |body| parse_token_body(body, 0).is_ok(),
    );
}

#[test]
fn oauth_account_id_field_budget() {
    assert_limit(
        "account id",
        MAX_OAUTH_FIELD_BYTES,
        |size| token_body(&jwt_with_account(&"a".repeat(size)), "r", 1.into()),
        |body| parse_token_body(body, 0).is_ok(),
    );
}

#[test]
fn oauth_device_authorization_field_budgets() {
    for field in ["device_auth_id", "user_code", "verification_uri"] {
        assert_limit(
            field,
            MAX_OAUTH_FIELD_BYTES,
            |size| device_authorization_body(field, size),
            |body| parse_device_authorization_body(body).is_ok(),
        );
    }
}

#[test]
fn oauth_expiry_budget() {
    let access = jwt_with_account("a");
    assert_eq!(
        parse_token_body(&token_body(&access, "r", 86_400.into()), 1)
            .expect("bounded expiry")
            .expires,
        86_400_001
    );
    assert!(parse_token_body(&token_body(&access, "r", 86_401.into()), 0).is_err());
    assert!(parse_token_body(&token_body(&access, "r", 1.into()), u64::MAX).is_err());
}

#[test]
fn oauth_poll_interval_budget() {
    for interval in [serde_json::json!(60), serde_json::json!(" 60 ")] {
        let body = serde_json::to_vec(&serde_json::json!({
            "device_auth_id":"d", "interval":interval, "user_code":"u", "verification_uri":"v"
        }))
        .expect("device JSON");
        assert_eq!(
            parse_device_authorization_body(&body)
                .expect("interval")
                .interval_seconds,
            60
        );
    }
    let body = br#"{"device_auth_id":"d","interval":61,"user_code":"u","verification_uri":"v"}"#;
    assert!(parse_device_authorization_body(body).is_err());
    assert_eq!(next_poll_interval(55, true).expect("slow down"), 60);
    assert!(next_poll_interval(60, true).is_err());
}

#[test]
fn oauth_refresh_token_field_budget() {
    let id_token = jwt_with_account("a");
    assert_limit(
        "refresh token",
        MAX_OAUTH_SECRET_BYTES,
        |size| token_body_with_id("access", &id_token, &"r".repeat(size), 1.into()),
        |body| parse_token_body(body, 0).is_ok(),
    );
}

#[test]
fn oauth_verifier_field_budget() {
    assert_limit(
        "code_verifier",
        MAX_OAUTH_FIELD_BYTES,
        |size| {
            serde_json::to_vec(&serde_json::json!({
                "authorization_code": "c",
                "code_verifier": "v".repeat(size),
            }))
            .expect("device poll JSON")
        },
        |body| parse_device_poll_body(body).is_ok(),
    );
}

fn device_authorization_body(field: &str, size: usize) -> Vec<u8> {
    let mut value = serde_json::json!({
        "device_auth_id": "d",
        "interval": 1,
        "user_code": "u",
        "verification_uri": "v",
    });
    value[field] = serde_json::Value::String("x".repeat(size));
    serde_json::to_vec(&value).expect("device JSON")
}

#[test]
fn oauth_loopback_rejects_a_truncated_request_header() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback binds");
    let address = listener.local_addr().expect("loopback address");
    let client = thread::spawn(move || {
        let mut stream = TcpStream::connect(address).expect("loopback connects");
        stream
            .write_all(b"GET /auth/callback?state=s&code=c HTTP/1.1\r\n")
            .expect("partial callback writes");
    });
    let (mut stream, _) = listener.accept().expect("callback accepts");

    assert!(read_loopback_callback(&mut stream, "s").is_err());
    client.join().expect("partial callback client completes");
}
