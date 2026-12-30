use crate::TaskChange;
use crate::api::{
    AgentsCall, ConfigCall, GitCall, HostCall, HostsCall, ProjectCall, RemoteCall, ThreadCall,
};
use crate::requests::Begins;

const TURN: &str = "Turn(thread.id())";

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
    let checked = |name| (name, "Checked".to_owned());
    assert_eq!(beginning(ProjectCall::CLASSES), [checked("Start")]);
    assert_eq!(
        beginning(AgentsCall::CLASSES),
        ["Create", "Mention"].map(checked)
    );
    let host = beginning(HostCall::CLASSES);
    assert_eq!(host.len(), 3);
    assert_eq!(host[0].0, "ChangeTask");
    let change = |change| HostCall::ChangeTask {
        id: "task".to_owned(),
        created_at: String::new(),
        change,
    };
    assert_eq!(change(TaskChange::RunNow).begins(), Begins::Checked);
    assert_eq!(change(TaskChange::Enabled(true)).begins(), Begins::Nothing);
    let workflow = |name| (name, "Workflow(run_id)".to_owned());
    assert_eq!(
        host[1..],
        ["AnswerWorkflow", "ResumeWorkflow"].map(workflow)
    );
    let thread = beginning(ThreadCall::CLASSES);
    let (turns, others): (Vec<_>, Vec<_>) = thread.iter().partition(|(_, class)| class == TURN);
    let names = |rows: Vec<&(&'static str, String)>| -> Vec<_> {
        rows.into_iter().map(|(name, _)| *name).collect()
    };
    assert_eq!(
        names(turns),
        [
            "Send",
            "SendQueuedNow",
            "HandoffStart",
            "LinkDecline",
            "RetrySetup"
        ]
    );
    assert_eq!(
        names(others),
        ["Answer", "RecoverFromLimit", "RunAutomationNow"]
    );
}
