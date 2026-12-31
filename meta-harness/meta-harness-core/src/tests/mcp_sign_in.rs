use serde_json::{Value, json};

use super::fake_t3::{Fake, fail, ok};
use super::thread::{follow_answering, projection};
use crate::api::ThreadCall;
use crate::event::{ItemDetail, McpSignIn, Secret};
use crate::thread::Thread;

const START: &str = "provider.mcpSignIn.start";
const COMPLETE: &str = "provider.mcpSignIn.complete";
const PAGE: &str = "https://linear.app/oauth/authorize?state=private";
const BACK: &str = "http://localhost:33418/callback?code=fake%2Fone-time&state=private";
const AT: &str = "2026-12-22T10:00:00.000Z";
const AT_MS: u64 = 1_797_933_600_000;

fn notices() -> Value {
    let notice = |id: &str, provider: Value, sign_in: Value| {
        json!({"id": id, "type": "system_notice", "status": "completed", "level": "info",
            "message": "Sign in to it in T3 Code for the agent to use it.", "updatedAt": AT,
            "providerThreadId": provider, "mcpSignIn": sign_in})
    };
    projection(json!({"turnItems": [
        notice("a", json!("old"), json!({"server": "Linear", "requested": true})),
        notice("b", json!("now"), json!({"server": "Linear"})),
        notice("c", Value::Null, json!({"server": "Docs"})),
        notice("d", json!("wiki"), json!({"server": "Wiki"})),
    ]}))
}

async fn asking(start: Value, complete: impl Fn(&str) -> Value + Send + 'static) -> (Fake, Thread) {
    follow_answering(notices(), 0, move |tag, _, id| {
        let error = |text: Value| {
            fail(
                id,
                json!([{"_tag": "Fail", "error": {"_tag": "ProviderMcpSignInError",
                "server": "Linear", "detail": text}}]),
            )
        };
        match tag {
            START => vec![ok(id, start.clone())],
            COMPLETE => match complete(BACK) {
                Value::String(text) => vec![error(json!(text))],
                done => vec![ok(id, done)],
            },
            _ => vec![ok(id, json!({}))],
        }
    })
    .await
}

fn back() -> Secret {
    Secret::from(format!(" {BACK}\n"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_signs_in_to_a_server_with_the_address_the_browser_ended_on() {
    let page = json!({"authorizationUrl": PAGE, "signedInAt": null});
    let (fake, thread) = asking(page, |_| json!({"signedInAt": AT})).await;
    let shown = thread.snapshot().transcript;
    let detail = |requested| ItemDetail::Notice {
        warning: false,
        sign_in: Some(McpSignIn {
            server: "Linear".into(),
            requested,
            at_ms: Some(AT_MS),
        }),
    };
    assert_eq!(shown[0].detail, detail(true));
    assert!(
        shown[0].text.contains("Sign in")
            && shown[0].text.contains("Linear")
            && shown[0].text.contains("setting")
    );
    assert_eq!(shown[1].detail, detail(false));
    assert!(
        shown[1].text.contains("Sign in")
            && shown[1].text.contains("Linear")
            && shown[1].text.contains("agent")
    );
    let unanswerable = ItemDetail::Notice {
        warning: false,
        sign_in: None,
    };
    assert_eq!(shown[2].detail, unanswerable);

    let started = thread.start_mcp_sign_in("Linear").await.unwrap();
    assert_eq!(started.url.as_deref(), Some(PAGE));
    assert_eq!(started.signed_in_ms, None);
    assert_eq!(started.provider_thread, "now");
    assert!(!format!("{started:?}").contains("private"));
    let done = thread.finish_mcp_sign_in("Linear", "now", &back()).await;
    assert_eq!(done, Ok(AT_MS));
    let of = json!({"threadId": thread.id(), "providerThreadId": "now", "server": "Linear"});
    let mut finished = of.clone();
    finished["callbackUrl"] = json!(BACK);
    assert_eq!(fake.payloads(COMPLETE), [finished]);

    for server in ["Docs", "Other"] {
        assert!(thread.start_mcp_sign_in(server).await.is_err());
        assert!(
            thread
                .finish_mcp_sign_in(server, "now", &back())
                .await
                .is_err()
        );
    }
    let empty = Secret::from(" ".to_owned());
    assert!(
        thread
            .finish_mcp_sign_in("Linear", "now", &empty)
            .await
            .is_err()
    );
    for (server, provider) in [
        ("Linear", "other"),
        ("Linear", "wiki"),
        ("Wiki", "now"),
        ("Wiki", "old"),
    ] {
        let stranger = thread.finish_mcp_sign_in(server, provider, &back()).await;
        assert!(stranger.is_err(), "{server} {provider}");
    }
    assert_eq!(fake.payloads(START), std::slice::from_ref(&of));
    assert_eq!(fake.payloads(COMPLETE).len(), 1);

    let earlier = thread.finish_mcp_sign_in("Linear", "old", &back()).await;
    assert_eq!(earlier, Ok(AT_MS));
    let mut finished = of;
    finished["providerThreadId"] = json!("old");
    finished["callbackUrl"] = json!(BACK);
    assert_eq!(fake.payloads(COMPLETE)[1], finished);
    let other = thread.finish_mcp_sign_in("Wiki", "wiki", &back()).await;
    assert_eq!(other, Ok(AT_MS));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_already_signed_in_needs_no_page_and_an_unsafe_page_is_not_offered() {
    let already = json!({"authorizationUrl": null, "signedInAt": AT});
    let (_fake, thread) = asking(already, |_| Value::Null).await;
    let started = thread.start_mcp_sign_in("Linear").await.unwrap();
    assert_eq!((started.url, started.signed_in_ms), (None, Some(AT_MS)));
    let silent = json!({"authorizationUrl": null, "signedInAt": null});
    let (_fake, thread) = asking(silent, |_| Value::Null).await;
    let error = thread.start_mcp_sign_in("Linear").await.unwrap_err();
    assert!(error.contains("did not confirm") && error.contains("sign-in"));
    let page =
        json!({"authorizationUrl": "https://linear.app\\@evil.example/", "signedInAt": null});
    let (_fake, thread) = asking(page, |_| Value::Null).await;
    assert!(thread.start_mcp_sign_in("Linear").await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pasted_address_shows_in_no_error_and_no_debug_output() {
    let page = json!({"authorizationUrl": PAGE, "signedInAt": null});
    for echo in [
        |back: &str| json!(format!("Could not use {back}")),
        |_: &str| json!("invalid_grant: fake%2Fone-time"),
        |_: &str| json!("invalid_grant: fake/one-time"),
    ] {
        let (_fake, thread) = asking(page.clone(), echo).await;
        let error = thread
            .finish_mcp_sign_in("Linear", "now", &back())
            .await
            .unwrap_err();
        assert!(
            !error.contains("one-time") && !error.contains("private"),
            "{error}"
        );
    }
    let (_fake, thread) = asking(page, |_| json!("The sign-in expired.")).await;
    let error = thread
        .finish_mcp_sign_in("Linear", "now", &back())
        .await
        .unwrap_err();
    assert!(error.contains("The sign-in expired."), "{error}");
    let call = ThreadCall::FinishMcpSignIn {
        server: "Linear".to_owned(),
        provider_thread: "now".to_owned(),
        address: back(),
    };
    assert!(!format!("{call:?}").contains("one-time"));
}
