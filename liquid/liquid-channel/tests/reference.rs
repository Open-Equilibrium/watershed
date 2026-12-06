#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::Path;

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
