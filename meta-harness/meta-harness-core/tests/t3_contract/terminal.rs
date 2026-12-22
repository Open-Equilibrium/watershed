use super::*;
use meta_harness_core::TerminalEvent;

pub(super) async fn check(thread: &remote::Thread) {
    thread.terminal_open("term-1", 80, 24).await.unwrap();
    let mut output = thread.terminal_events("term-1", 80, 24).await.unwrap();

    for marker in ["", "terminal-42-marker"] {
        if !marker.is_empty() {
            thread
                .terminal_write("term-1", "echo terminal-$((6*7))-marker\r")
                .await
                .unwrap();
        }
        tokio::time::timeout(Duration::from_secs(60), async {
            let mut text = String::new();
            while let Some(event) = output.recv().await.unwrap() {
                match event {
                    TerminalEvent::Snapshot { history, .. } => text.push_str(&history),
                    TerminalEvent::Output { data, .. } => text.push_str(&data),
                    _ => continue,
                }
                if !text.is_empty() && text.contains(marker) {
                    return;
                }
            }
            panic!("terminal ended before printing {marker}");
        })
        .await
        .expect("the shell prints its prompt and command output");
    }
    assert_eq!(thread.terminals().await.unwrap(), ["term-1"]);
    thread.terminal_resize("term-1", 100, 30).await.unwrap();
    thread.terminal_clear("term-1").await.unwrap();
    thread.terminal_close("term-1").await.unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(60), async {
        while let Some(event) = output.recv().await.unwrap() {
            if event == TerminalEvent::Closed {
                return true;
            }
        }
        false
    })
    .await;
    assert!(closed.expect("T3 reports the terminal closed within a minute"));
}
