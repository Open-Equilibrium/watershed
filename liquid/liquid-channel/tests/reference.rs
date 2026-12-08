#![allow(clippy::unwrap_used)]

use liquid_channel::{COMMANDS, TOPICS, topic_reference};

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
