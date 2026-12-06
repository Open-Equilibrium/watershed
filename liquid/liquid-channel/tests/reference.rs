#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::Path;

use liquid_app_runtime::SDK_DECLARATIONS;
use liquid_channel::{
    COMMANDS, ERROR_CODES, TOPICS, agent_reference, app_limits_table, topic_reference,
};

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

#[test]
fn help_workspace_lists_every_error_code_the_channel_can_send() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    let mut sent = BTreeSet::new();
    for folder in [
        "liquid-core/src",
        "liquid-bridge/src",
        "liquid-cli/src",
        "liquid-channel/src",
    ] {
        collect_codes(Path::new(&format!("{root}/{folder}")), &mut sent);
    }
    let listed: BTreeSet<String> = ERROR_CODES
        .iter()
        .map(|(code, _)| code.to_string())
        .collect();
    assert_eq!(sent, listed);
}

fn collect_codes(folder: &Path, sent: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_codes(&path, sent);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            for marker in ["Failure::new(", "Failure::limit("] {
                for (index, _) in text.match_indices(marker) {
                    let rest = text[index + marker.len()..].trim_start();
                    if let Some(quoted) = rest.strip_prefix('"')
                        && let Some(end) = quoted.find('"')
                    {
                        sent.insert(quoted[..end].to_owned());
                    }
                }
            }
        }
    }
}

#[test]
fn the_apps_workflow_starts_with_app_new_and_never_runs_an_app_while_checking() {
    let apps = topic_reference("apps").unwrap();
    let first_step = apps.lines().find(|line| line.starts_with("1.")).unwrap();
    assert!(
        first_step.contains("liq app new <page> <name>"),
        "{first_step}"
    );
    assert!(apps.contains("Never use liq app run while checking"));
    assert!(apps.contains("liq app press <app> \"#<id>\""));
}

#[test]
fn the_agent_reference_includes_the_workspace_and_tables_topics() {
    let reference = agent_reference();
    assert!(reference.contains("no_grant: the person has not allowed"));
    assert!(reference.contains("Rows are read with table rows"));
}

#[test]
fn the_sdk_pages_a_list_by_start_and_limit() {
    assert!(SDK_DECLARATIONS.contains("start?: number; limit?: number"));
}

#[test]
fn only_app_and_channel_limits_are_said_to_name_their_value() {
    let reference = agent_reference();
    assert!(
        reference.contains("App and channel limits also name the limit and its value"),
        "{reference}"
    );
    assert!(!reference.contains("names it, its value"), "{reference}");
    assert!(!reference.contains("a limit also its value"), "{reference}");
}
