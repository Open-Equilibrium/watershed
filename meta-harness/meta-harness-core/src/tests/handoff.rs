use crate::event::{ItemDetail, ItemId, ItemKind, ItemStatus, TurnId};
use crate::handoff::render;
use crate::thread::ChatItem;

fn item(kind: ItemKind, text: String, n: u64) -> ChatItem {
    ChatItem {
        id: ItemId(n),
        turn: TurnId(n),
        kind,
        detail: ItemDetail::None,
        text,
        status: Some(ItemStatus::Completed),
        duration_ms: None,
        at_ms: None,
        attached: Default::default(),
        place: None,
    }
}

#[test]
fn a_handoff_names_the_command_file_error_and_plan_it_keeps_and_drops_the_rest() {
    let tool = |kind, target: &str, text: &str, n| ChatItem {
        detail: ItemDetail::Tool {
            name: "edit".to_owned(),
            target: target.to_owned(),
            used: None,
        },
        ..item(kind, text.to_owned(), n)
    };
    let transcript = vec![
        tool(ItemKind::CommandExecution, "cargo test", "ok", 1),
        tool(ItemKind::FileChange, "src/lib.rs", "", 2),
        item(ItemKind::Error, "boom".to_owned(), 3),
        item(ItemKind::ProposedPlan, "Plan A".to_owned(), 4),
        item(ItemKind::DynamicToolCall, "hidden tool".to_owned(), 5),
        item(ItemKind::TaskList, "hidden tasks".to_owned(), 6),
    ];
    let text = render("main", &transcript);
    assert!(text.contains("[Historical assistant; command_execution]\nCommand: cargo test\nok"));
    assert!(text.contains("[Historical assistant; file_change]\nFile change: src/lib.rs"));
    assert!(text.contains("[Historical assistant; error]\nboom"));
    assert!(text.contains("[Historical assistant; proposed_plan]\nPlan A"));
    assert!(
        !text.contains("hidden"),
        "tool calls and task lists are left out"
    );
}
