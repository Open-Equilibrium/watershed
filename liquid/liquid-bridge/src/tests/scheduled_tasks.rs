use meta_harness_core::{Automation, Delivery, RunStatus, Schedule, ScheduleKind, ScheduledTask};

use crate::api::scheduled_tasks::{BridgeScheduledTask, BridgeTaskEdit};
use crate::mirror::Mirror;

#[test]
fn a_task_shows_hidden_characters_and_saving_it_unchanged_keeps_them() {
    let task = ScheduledTask {
        automation: Automation {
            id: "t1".into(),
            title: "Night\u{202e}ly".into(),
            schedule: Schedule {
                kind: ScheduleKind::FixedTime,
                every_ms: None,
                time_of_day: Some("07:30".into()),
                weekdays: vec![1, 5],
                run_at: None,
            },
            enabled: true,
            runtime_mode: "full-access".into(),
            next_run_ms: None,
            last_run: RunStatus::Failed,
            blocked_by_policy: None,
            delivery: Some(Delivery::SteerOrStart),
        },
        prompt: "one\ntw\u{200b}o".into(),
        thread: Some("thread-1".into()),
        failure: Some("No\u{202e} model".into()),
    };
    let shown: BridgeScheduledTask = task.clone().mirror();
    assert_eq!(shown.automation.title, "Night<U+202E>ly");
    assert_eq!(shown.prompt, "one\ntw<U+200B>o");
    assert_eq!(shown.failure.as_deref(), Some("No<U+202E> model"));
    let saved = BridgeTaskEdit {
        title: Some(shown.automation.title),
        prompt: Some(shown.prompt),
        schedule: Some(shown.automation.schedule),
        delivery: shown.automation.delivery,
    }
    .to_core()
    .unwrap();
    assert_eq!(saved.title, Some(task.automation.title));
    assert_eq!(saved.prompt, Some(task.prompt));
    assert_eq!(saved.schedule, Some(task.automation.schedule));
    assert_eq!(saved.delivery, task.automation.delivery);
}
