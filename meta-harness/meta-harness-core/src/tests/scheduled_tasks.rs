use serde_json::json;

use crate::host::scheduled_tasks::scheduled_task;
use crate::{Delivery, RunStatus};

#[test]
fn a_task_names_the_thread_it_continues_and_why_its_last_run_failed() {
    let task = |mode: &str| {
        scheduled_task(&json!({
            "id": "t1", "title": "Morning", "prompt": "Check the feeds.", "enabled": true,
            "schedule": {"type": "interval", "everyMs": 60000}, "threadId": "thread-1",
            "threadMode": mode, "sendMode": "auto", "lastRunStatus": "failed",
            "lastRunError": "No model",
        }))
        .unwrap()
    };
    let bound = task("continue");
    assert_eq!(bound.prompt, "Check the feeds.");
    assert_eq!(bound.thread.as_deref(), Some("thread-1"));
    assert_eq!(bound.failure.as_deref(), Some("No model"));
    assert_eq!(bound.automation.last_run, RunStatus::Failed);
    assert_eq!(bound.automation.delivery, Some(Delivery::SteerOrStart));
    let fresh = task("new_thread");
    assert_eq!((fresh.thread, fresh.automation.delivery), (None, None));
}
