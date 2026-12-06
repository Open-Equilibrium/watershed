use crate::runtime::{
    execution_plan::ToolSideEffectMode,
    types::{
        EVENT_STREAM_LIMITS, MAX_SESSION_BUNDLE_BYTES, MAX_SESSION_CONTEXT_MANIFEST_BYTES,
        MAX_SESSION_EVENT_BYTES, MAX_SESSION_METADATA_BYTES, MAX_SESSION_OBJECT_TOTAL_BYTES,
    },
};

#[test]
fn productive_event_storage_uses_the_approved_reservation_limit() {
    assert_eq!(MAX_SESSION_EVENT_BYTES, 352 * 1024 * 1024);
    assert_eq!(EVENT_STREAM_LIMITS.max_segments, 22);
    assert_eq!(
        MAX_SESSION_OBJECT_TOTAL_BYTES,
        MAX_SESSION_BUNDLE_BYTES
            - (352 * 1024 * 1024)
            - MAX_SESSION_CONTEXT_MANIFEST_BYTES
            - MAX_SESSION_METADATA_BYTES
    );
}

#[test]
fn tool_side_effect_modes_separate_planning_and_execution() {
    assert!(ToolSideEffectMode::Apply.should_execute_tool(1));
    assert!(!ToolSideEffectMode::Plan.should_execute_tool(1));
    for mode in [ToolSideEffectMode::Apply, ToolSideEffectMode::Plan] {
        assert!(!mode.should_preflight_tool(1));
    }
}
