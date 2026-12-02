use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex};

use liquid_core::{BlockId, PageId};
use serde_json::json;

use super::app_view::todo_fixture;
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
