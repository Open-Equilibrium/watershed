use crate::runtime::{
    context::{
        ContextModelProfile, bounded_context_array_source, context_source, context_source_bytes,
    },
    types::RuntimeError,
};

#[test]
fn context_profile_requires_a_usable_input_budget() {
    let profile = |context_limit| ContextModelProfile {
        context_limit,
        id: "profile-v0",
        output_reserve: 8,
        safety_margin: 3,
    };
    assert!(matches!(
        profile(10).input_budget_tokens(),
        Err(RuntimeError::Protocol(message)) if message.contains("reserves more tokens")
    ));
    assert!(matches!(
        profile(11).input_budget_tokens(),
        Err(RuntimeError::Protocol(message)) if message.contains("leaves no input budget")
    ));
    assert!(matches!(profile(12).input_budget_tokens(), Ok(1)));
}

#[test]
fn empty_context_array_source_enforces_its_canonical_wrapper_budget() {
    let source_id = "empty-source";
    let expected = context_source(source_id, serde_json::json!([]));
    let required_bytes = context_source_bytes(&expected)
        .expect("empty source serializes")
        .len();
    let empty_items = || std::iter::empty::<Result<Option<serde_json::Value>, RuntimeError>>();

    let err = match bounded_context_array_source(source_id, empty_items(), required_bytes - 1) {
        Err(err) => err,
        Ok(_) => panic!("the canonical empty wrapper must fit its source budget"),
    };
    assert!(matches!(
        err,
        RuntimeError::ContextBudgetExceeded {
            input_budget_tokens,
            required_bytes: actual_required,
        } if input_budget_tokens == required_bytes - 1 && actual_required == required_bytes
    ));

    let actual = bounded_context_array_source(source_id, empty_items(), required_bytes)
        .expect("the exact empty-wrapper boundary must fit");
    assert_eq!(actual.source_id, expected.source_id);
    assert_eq!(actual.content, expected.content);
}
