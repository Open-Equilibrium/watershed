use crate::TaskChange;
use crate::api::{
    AgentsCall, ConfigCall, GitCall, HostCall, HostsCall, ProjectCall, RemoteCall, ThreadCall,
};
use crate::requests::Begins;

fn beginning(classes: &[(&'static str, &'static str)]) -> Vec<(&'static str, String)> {
    classes
        .iter()
        .filter(|(_, class)| *class != "Nothing")
        .map(|(name, class)| {
            (
                *name,
                class.split_whitespace().collect::<Vec<_>>().join(" "),
            )
        })
        .collect()
}

#[test]
fn only_these_requests_can_begin_work_of_an_agent() {
    let none: [(&str, String); 0] = [];
    assert_eq!(beginning(GitCall::CLASSES), none);
    assert_eq!(beginning(ConfigCall::CLASSES), none);
    assert_eq!(beginning(HostsCall::CLASSES), none);
    assert_eq!(beginning(RemoteCall::CLASSES), none);
    let called = |classes, class: &str| -> Vec<&'static str> {
        let rows = beginning(classes).into_iter();
        rows.filter(|(_, own)| own == class)
            .map(|(name, _)| name)
            .collect()
    };
    let depends = |classes| -> Vec<&'static str> {
        let rows = beginning(classes).into_iter();
        rows.filter(|(_, own)| own.contains(" { "))
            .map(|(name, _)| name)
            .collect()
    };
    assert_eq!(
        called(ProjectCall::CLASSES, "New(start.permissions)"),
        ["Start"]
    );
    assert_eq!(depends(ProjectCall::CLASSES), ["Change"]);
    assert_eq!(beginning(ProjectCall::CLASSES).len(), 2);
    assert_eq!(
        called(AgentsCall::CLASSES, "New(new.permissions)"),
        ["Create"]
    );
    assert_eq!(
        called(AgentsCall::CLASSES, "Checked"),
        [
            "AddRoutine",
            "RequestRoutine",
            "Undo",
            "Apply",
            "StartRoutines",
            "Mention"
        ]
    );
    assert_eq!(beginning(AgentsCall::CLASSES).len(), 7);
    assert_eq!(
        called(HostCall::CLASSES, "New(task.setup.permissions)"),
        ["AddTask"]
    );
    assert_eq!(called(HostCall::CLASSES, "Checked"), ["RenewTaskWebhook"]);
    assert_eq!(
        called(HostCall::CLASSES, "Workflow(run_id)"),
        ["AnswerWorkflow", "ResumeWorkflow"]
    );
    assert_eq!(depends(HostCall::CLASSES), ["ChangeTask"]);
    assert_eq!(beginning(HostCall::CLASSES).len(), 5);
    let change = |change| {
        let call = HostCall::ChangeTask {
            id: "task".to_owned(),
            created_at: String::new(),
            change,
        };
        call.begins() == Begins::Nothing
    };
    assert!(change(TaskChange::Enabled(false)) && change(TaskChange::Delete));
    assert!(!change(TaskChange::Enabled(true)) && !change(TaskChange::RunNow));
    assert_eq!(
        called(ThreadCall::CLASSES, "Turn(thread.id())"),
        [
            "Send",
            "SendQueuedNow",
            "HandoffStart",
            "LinkDecline",
            "RetrySetup"
        ]
    );
    assert_eq!(
        called(ThreadCall::CLASSES, "Later(thread.id())"),
        [
            "Fork",
            "SideChat",
            "EditQueued",
            "SetAutomationDelivery",
            "RunAutomationNow",
            "MoveQueued"
        ]
    );
    assert_eq!(
        depends(ThreadCall::CLASSES),
        ["Answer", "RecoverFromLimit", "SetAutomationEnabled"]
    );
    assert_eq!(beginning(ThreadCall::CLASSES).len(), 14);
}
