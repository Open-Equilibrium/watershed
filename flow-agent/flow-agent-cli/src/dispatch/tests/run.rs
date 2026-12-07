use super::super::{dispatch_in_workspace, execution::set_run_activation_observer};
use crate::{interrupt::InterruptCoordinator, test_support};

fn smoke_run_args() -> Vec<String> {
    ["run", "smoke-flow"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[test]
fn fixture_run_keeps_the_productive_interrupt_coordinator_idle() {
    if test_support::run_current_test_isolated_session_home() {
        return;
    }

    let workspace = test_support::workspace_copy("smoke-flow");
    set_run_activation_observer(|| {
        assert_eq!(
            flow_agent_core::request_productive_interrupt(),
            flow_agent_core::ProductiveInterruptAction::Exit
        );
    });
    let args = smoke_run_args();

    dispatch_in_workspace(&args, &InterruptCoordinator::new(), &workspace)
        .expect("fixture run completes without productive activation");
}
