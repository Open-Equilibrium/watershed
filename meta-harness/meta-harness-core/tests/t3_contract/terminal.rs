use super::*;
use meta_harness_core::TerminalEvent;

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_terminal_runs_a_command_streams_its_output_and_closes() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start(
            "Open a terminal",
            worktree(),
            Permissions::FullAccess,
        ))
        .await
        .unwrap();

    thread.terminal_open("term-1", 80, 24).await.unwrap();
    let mut output = thread.terminal_events("term-1", 80, 24).await.unwrap();

    // The shell takes input only once it has printed its prompt; an earlier write ends it.
    let prompted = tokio::time::timeout(Duration::from_secs(60), async {
        while let Some(event) = output.recv().await {
            match event {
                TerminalEvent::Snapshot { history, .. } if !history.is_empty() => return true,
                TerminalEvent::Output { .. } => return true,
                _ => {}
            }
        }
        false
    })
    .await;
    assert!(prompted.expect("the shell printed its prompt within a minute"));

    thread
        .terminal_write("term-1", "echo terminal-$((6*7))-marker\r")
        .await
        .unwrap();

    // The typed command reads `$((6*7))`; only the shell's output reads `42`.
    let printed = tokio::time::timeout(Duration::from_secs(60), async {
        let mut text = String::new();
        while let Some(event) = output.recv().await {
            match event {
                TerminalEvent::Snapshot { history, .. } => text.push_str(&history),
                TerminalEvent::Output { data } => text.push_str(&data),
                _ => {}
            }
            if text.contains("terminal-42-marker") {
                return true;
            }
        }
        false
    })
    .await;
    assert!(printed.expect("the shell printed the command's output within a minute"));

    thread.terminal_close("term-1").await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(60), async {
        while let Some(event) = output.recv().await {
            if event == TerminalEvent::Closed {
                return true;
            }
        }
        false
    })
    .await;
    assert!(closed.expect("T3 reports the terminal closed within a minute"));
    service.stop().await;
}
