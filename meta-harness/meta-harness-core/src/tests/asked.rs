use std::time::Duration;

use super::{Dir, ended, read};
use crate::asked::{Unanswered, asked};

fn shell(script: &str) -> tokio::process::Command {
    let mut command = tokio::process::Command::new("/bin/sh");
    command.args(["-c", script]);
    command
}

#[tokio::test]
async fn a_program_that_never_ends_or_leaves_a_child_talking_is_stopped_with_all_it_started() {
    let dir = Dir::new();
    let child = dir.join("child");
    let note = format!("sleep 30 & echo $! > '{}'", child.display());
    for script in [format!("{note}; wait"), note] {
        let started = std::time::Instant::now();
        let answer = asked(shell(&script), "The clock", "", Duration::from_secs(1), 64).await;
        assert!(started.elapsed() < Duration::from_secs(10), "{script}");
        let Err(Unanswered::TooSlow(text)) = answer else {
            panic!("{script} answered");
        };
        assert_eq!(
            text,
            "The clock: it took longer than 1 seconds and was stopped"
        );
        let pid = read(&child).trim().to_owned();
        super::until(format!("the end of {script}"), || ended(&pid)).await;
    }
}

#[tokio::test]
async fn an_answer_tells_not_started_from_failed_and_keeps_to_its_size() {
    let ask = |command, input| asked(command, "The clock", input, Duration::from_secs(20), 4);
    let missing = ask(tokio::process::Command::new("/no/such/clock"), "").await;
    assert!(matches!(missing, Err(Unanswered::NotStarted(text)) if text.contains("The clock")));
    let failed = ask(shell("printf broken >&2; exit 1"), "").await.unwrap();
    let failed = failed.said().unwrap_err();
    assert_eq!(failed, Unanswered::Failed("The clock: brok".to_owned()));
    let told = ask(shell("read word; printf \"$word\""), "noon and later\n").await;
    assert_eq!(told.unwrap().said(), Ok("noon".to_owned()));
}

#[tokio::test]
async fn a_program_that_closes_its_input_early_cannot_report_success() {
    let input = "x".repeat(2 * 1024 * 1024);
    let result = asked(
        shell("exit 0"),
        "The reader",
        &input,
        Duration::from_secs(10),
        64,
    )
    .await;
    assert!(matches!(result, Err(Unanswered::Failed(_))));
}
