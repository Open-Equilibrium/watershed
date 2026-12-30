use crate::{Attached, ChatItem, ItemDetail, ItemId, ItemKind, TurnId};
use crate::{Outgoing, ReviewComment, ThreadReference, composer};

#[test]
fn a_thread_added_to_a_message_goes_along_as_a_record_the_agent_can_read() {
    let side = ThreadReference {
        environment: "env-1".into(),
        thread: "thread-2".into(),
        title: "Why [this]?\n".into(),
    };
    let (text, context) = composer::message(
        "Use it.",
        &Outgoing {
            threads: vec![side],
            ..Default::default()
        },
    )
    .unwrap();
    let record = &context.unwrap()["records"][0];
    assert_eq!(record["kind"], "thread");
    assert_eq!(record["environmentId"], "env-1");
    assert_eq!(record["threadId"], "thread-2");
    assert_eq!(record["title"], "Why this ?");
    let id = record["contextId"].as_str().unwrap();
    assert_eq!(
        text,
        format!("[Why this ?](t3-context://v1/thread/{id}) Use it.")
    );
}

#[test]
fn a_handoff_keeps_the_proposed_plan() {
    let plan = ChatItem {
        id: ItemId(1),
        turn: TurnId(1),
        kind: ItemKind::ProposedPlan,
        detail: ItemDetail::None,
        text: "Plan A".to_owned(),
        status: None,
        duration_ms: None,
        at_ms: None,
        attached: Attached::default(),
        place: None,
    };
    let text = crate::handoff::render("main", &[plan]);
    assert!(text.contains("[Historical assistant; proposed_plan]\nPlan A"));
}

#[test]
fn a_review_comment_keeps_within_the_limits_t3_enforces() {
    let long = ReviewComment {
        section_id: "s".repeat(300),
        section_title: "t".repeat(3_000),
        file_path: "🦀".repeat(1_100),
        start_index: 2,
        end_index: 3,
        range_label: "r".repeat(3_000),
        text: "x".repeat(20_000),
        diff: "y".repeat(40_000),
        fence_language: Some("l".repeat(100)),
    };
    let (_, context) = crate::review::entry(&long).unwrap();
    let record = &context;
    for (field, max) in [
        ("sectionId", 255),
        ("sectionTitle", 2_048),
        ("filePath", 2_048),
        ("rangeLabel", 2_048),
        ("fenceLanguage", 64),
        ("label", 200),
        ("text", 16_000),
        ("diff", 32_000),
    ] {
        let value = record[field].as_str().unwrap();
        assert!(
            value.encode_utf16().count() <= max,
            "{field} keeps T3's limit of {max} UTF-16 units"
        );
    }
    assert_eq!(
        record["text"].as_str().unwrap().encode_utf16().count(),
        16_000
    );
    let sent = |count| {
        let outgoing = Outgoing {
            review_comments: vec![
                ReviewComment {
                    diff: "\u{1}".repeat(32_000),
                    ..long.clone()
                };
                count
            ],
            ..Default::default()
        };
        composer::message("", &outgoing)
    };
    assert!(sent(1).is_ok());
    assert!(sent(200).unwrap_err().contains("too large"));
    assert!(sent(201).unwrap_err().contains("at most 200"));
    for invalid in [
        ReviewComment {
            start_index: 3,
            end_index: 2,
            ..long.clone()
        },
        ReviewComment {
            section_id: String::new(),
            ..long
        },
    ] {
        assert!(crate::review::entry(&invalid).is_err());
    }
}
