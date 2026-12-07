use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex};

use liquid_core::{BlockId, PageId};
use serde_json::json;

use super::app_view::todo_fixture;
use crate::api::workspace::{BridgeResource, BridgeResourceKind};
use crate::app_query;
use crate::subscriptions::AppQuery;

#[test]
fn a_panicking_query_frees_the_runner_and_fails_its_rerun() {
    let (_folder, workspace, page, app) = todo_fixture("app-query-panic");
    let shared = workspace.inner.clone();
    let delivered: Arc<Mutex<Vec<Result<String, String>>>> = Arc::default();
    let sink = delivered.clone();
    {
        let mut inner = shared.lock().unwrap();
        let call = inner.owner_call();
        let query = AppQuery::new(
            PageId::parse(&page).unwrap(),
            BlockId::parse(&app).unwrap(),
            "open".into(),
            json!({}),
            call,
            Box::new(move |outcome| {
                sink.lock().unwrap().push(outcome);
                true
            }),
        );
        inner.follow_query(7, query).unwrap();
        assert!(inner.claim_runner());
    }
    let panicked = std::panic::catch_unwind(AssertUnwindSafe(|| {
        app_query::drain_with(shared.clone(), |_, _| panic!("a query that panics"));
    }));
    assert!(panicked.is_err());
    let mut inner = shared.lock().unwrap();
    assert!(!inner.runner_claimed());
    assert_eq!(
        delivered.lock().unwrap().as_slice(),
        [Err("the App query stopped".to_owned())]
    );
    inner.subscriptions.schedule(&[7]);
    assert!(inner.subscriptions.has_ready());
}

#[test]
fn an_app_worker_is_released_when_its_last_query_closes_while_a_change_feed_follows_the_app() {
    let (_folder, workspace, page, app) = todo_fixture("app-query-release");
    let follow = BridgeResource {
        kind: BridgeResourceKind::App,
        area: None,
        page: None,
        block: Some(app.clone()),
    };
    workspace.watch(1, follow, |_| true).unwrap();
    workspace
        .watch_app_query(2, page, app.clone(), "open".into(), |_| true)
        .unwrap();
    workspace.settle_reruns();
    let block = BlockId::parse(&app).unwrap();
    assert!(workspace.with_core(|core| core.app_hosted(&block)).unwrap());
    workspace.close(2);
    assert!(!workspace.with_core(|core| core.app_hosted(&block)).unwrap());
}
