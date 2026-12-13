use meta_harness_core::{BrowserTab, BrowserTabState, BrowserViewItem};

use crate::api::browser::{
    BridgeBrowserTab, BridgeBrowserTabState, BridgeBrowserViewKind, view_item,
};

#[test]
fn a_server_browser_tab_keeps_its_page_failure_history_and_agent_across_the_bridge() {
    let tab = BridgeBrowserTab::from(BrowserTab {
        tab: "tab-1".to_owned(),
        url: Some("http://localhost:3000/".to_owned()),
        title: Some("Dev".to_owned()),
        state: BrowserTabState::Failed {
            code: -105,
            description: "Name not resolved".to_owned(),
        },
        can_go_back: true,
        can_go_forward: false,
        agent: true,
        reveal: Some("reveal-1".to_owned()),
    });
    assert_eq!(tab.state, BridgeBrowserTabState::Failed);
    assert_eq!(
        (tab.failure_code, tab.failure.as_deref()),
        (Some(-105), Some("Name not resolved"))
    );
    assert!(tab.can_go_back && !tab.can_go_forward && tab.agent);
    assert_eq!(tab.reveal.as_deref(), Some("reveal-1"));
}

#[test]
fn a_view_passes_frames_as_bytes_messages_as_json_and_its_close_code() {
    let frame = view_item(BrowserViewItem::Frame("/9j/4A==".to_owned())).unwrap();
    assert_eq!(
        (frame.kind, frame.frame),
        (BridgeBrowserViewKind::Frame, vec![0xff, 0xd8, 0xff, 0xe0])
    );

    let message = view_item(BrowserViewItem::Message(
        serde_json::json!({"type": "pointer", "x": 4}),
    ))
    .unwrap();
    assert_eq!(message.kind, BridgeBrowserViewKind::Message);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&message.message).unwrap(),
        serde_json::json!({"type": "pointer", "x": 4})
    );

    let closed = view_item(BrowserViewItem::Closed {
        code: 4404,
        reason: "gone".to_owned(),
    })
    .unwrap();
    assert_eq!(
        (closed.kind, closed.code, closed.message.as_str()),
        (BridgeBrowserViewKind::Closed, 4404, "gone")
    );

    assert!(view_item(BrowserViewItem::Frame("not base64!".to_owned())).is_err());
}
