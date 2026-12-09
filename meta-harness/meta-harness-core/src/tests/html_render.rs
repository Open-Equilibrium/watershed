use serde_json::{Value, json};

use super::thread::{follow_answering, projection};
use crate::event::{HtmlRender, ItemDetail, ItemKind};
use crate::thread::record::describe;

fn render_item(tool: &str, status: &str, output: Value) -> Value {
    json!({"id": "h1", "runId": "r1", "type": "dynamic_tool", "title": "Render", "toolName": tool,
           "status": status, "input": "{}", "output": output})
}

fn reference() -> Value {
    json!({"htmlRender": {"attachmentId": "thread-1-abc-html", "title": "  Sales chart ", "height": 4000,
           "heights": [[728, 500], [320, 30]]}})
}

#[test]
fn a_completed_html_render_call_of_t3s_server_is_a_render_and_anything_else_a_tool() {
    let render = ItemDetail::HtmlRender(HtmlRender {
        attachment_id: "thread-1-abc-html".to_owned(),
        title: "Sales chart".to_owned(),
        height: 2000,
        heights: vec![(320, 80), (728, 500)],
    });
    for tool in [
        "mcp__t3-code__html_render",
        "mcp__t3_code_direct__html_render",
        "t3-code · html_render",
        "html_render",
        "execute",
    ] {
        assert_eq!(
            describe(&render_item(tool, "completed", reference())),
            Some((ItemKind::DynamicToolCall, render.clone())),
            "{tool}"
        );
    }
    for item in [
        render_item("mcp__t3-code__html_render", "running", reference()),
        render_item("mcp__other__html_render", "completed", reference()),
        render_item(
            "mcp__t3-code__html_render",
            "completed",
            json!({"isError": true, "htmlRender": reference()["htmlRender"]}),
        ),
        render_item(
            "mcp__t3-code__html_render",
            "completed",
            json!({"htmlRender": {"title": "x", "height": 100}}),
        ),
    ] {
        assert!(matches!(
            describe(&item),
            Some((ItemKind::DynamicToolCall, ItemDetail::Tool { .. }))
        ));
    }
    let untitled = render_item(
        "html_render",
        "completed",
        json!({"htmlRender": {"attachmentId": "a", "title": "   ", "height": 10}}),
    );
    assert_eq!(
        describe(&untitled),
        Some((
            ItemKind::DynamicToolCall,
            ItemDetail::HtmlRender(HtmlRender {
                attachment_id: "a".to_owned(),
                title: "HTML".to_owned(),
                height: 80,
                heights: vec![],
            })
        ))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_render_page_is_asked_of_t3_as_an_inline_html_attachment() {
    let (fake, thread) = follow_answering(projection(json!({})), 1, |_, _, id| {
        vec![super::fake_t3::ok(id, json!({}))]
    })
    .await;
    assert_eq!(
        thread
            .html_render_page("thread-1-abc-html", "Sales: Q1/Q2")
            .await,
        Err("T3 gave no address for the page".to_owned())
    );
    assert_eq!(
        fake.payloads("assets.createUrl"),
        vec![
            json!({"resource": {"_tag": "attachment", "attachmentId": "thread-1-abc-html",
            "fileName": "Sales Q1 Q2.html", "mimeType": "text/html", "disposition": "inline"}})
        ]
    );
}

#[test]
fn a_send_to_user_call_is_the_agents_own_words() {
    let sent = |output: Value| {
        json!({"id": "s1", "runId": "r1", "type": "dynamic_tool", "title": "Send",
               "toolName": "mcp__t3-code__send_to_user", "status": "completed", "output": output})
    };
    assert_eq!(
        describe(&sent(json!({"sentMessage": "## Draft\nHere it is."}))),
        Some((
            ItemKind::DynamicToolCall,
            ItemDetail::Sent {
                text: "## Draft\nHere it is.".to_owned()
            }
        ))
    );
    for output in [
        json!({"sentMessage": "   "}),
        json!({"sentMessage": "x".repeat(4001)}),
        json!({"isError": true, "sentMessage": "hi"}),
    ] {
        assert!(matches!(
            describe(&sent(output)),
            Some((_, ItemDetail::Tool { .. }))
        ));
    }
}
