use liquid_channel::{COMMANDS, TOPICS, agent_reference, app_limits_table, topic_reference};

#[test]
fn the_reference_names_every_command_the_app_sdk_and_every_limit() {
    let reference = agent_reference();
    for usage in COMMANDS.iter().map(|command| command.usage) {
        assert!(reference.contains(usage), "{usage}");
    }
    assert!(reference.contains("export declare function Stack"));
    assert!(reference.contains(&app_limits_table()));
}

#[test]
fn every_command_appears_under_one_help_topic() {
    let topics: Vec<String> = TOPICS
        .iter()
        .map(|topic| topic_reference(topic).unwrap())
        .collect();
    for usage in COMMANDS.iter().map(|command| command.usage) {
        assert!(topics.iter().any(|text| text.contains(usage)), "{usage}");
    }
}

#[test]
fn an_unknown_help_topic_has_no_reference() {
    assert!(topic_reference("everything").is_none());
}

#[test]
fn every_name_the_app_sdk_exports_is_declared_for_agents() {
    let runtime = include_str!("../../liquid-app-runtime/src/sdk.js");
    let declared = liquid_app_runtime::SDK_DECLARATIONS;
    let exported: Vec<&str> = runtime
        .lines()
        .filter_map(|line| {
            line.strip_prefix("export const ")
                .or_else(|| line.strip_prefix("export function "))
        })
        .filter_map(|rest| {
            rest.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
        })
        .filter(|name| !matches!(*name, "Fragment" | "h"))
        .collect();
    assert!(exported.contains(&"table") && exported.contains(&"connection"));
    for name in exported {
        assert!(
            declared.contains(&format!("function {name}("))
                || declared.contains(&format!("function {name}<")),
            "{name} is exported to Apps but not declared in help apps"
        );
    }
}

#[test]
fn the_architecture_document_carries_the_app_limits_table() {
    let document = include_str!("../../../docs/concept/liquid-client-architecture.md");
    assert!(document.contains(&app_limits_table()));
}
