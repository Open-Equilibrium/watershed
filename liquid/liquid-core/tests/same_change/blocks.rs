use super::*;
use liquid_core::{
    Binding, ChartSetup, ChartSource, ChartValue, Content, DrawingStyle, Element, ElementChange,
    Frame, InkColor, LineStyle, TextStyle,
};
use serde_json::{Value, json};

pub fn blocks(repeated: &mut Repeated) {
    let Things {
        mut w,
        page,
        section,
        shown: words,
        table,
        status,
        number,
        ..
    } = Things::new();
    let page = &page;
    let (_, typed) = common::section(&mut w, page, None, "let a = 1;");
    let split = SectionEdit::Split {
        at: 5,
        style: TextStyle::Paragraph,
    };
    apply(&mut w, edit(page, &section, split)).unwrap();
    let on_page = |kind: &str, more: Value| change_of(kind, json!({ "page": page }), more);
    let on = |kind: &str, block: &BlockId, more: Value| {
        change_of(kind, json!({ "page": page, "block": block }), more)
    };
    let turn = on_page("TurnIntoCode", json!({ "view": typed, "at": 0 }));
    let (code, _) = block(&mut w, turn);
    let (sum, line) = calculation(&mut w, page);
    let chart = chart_block(&mut w, page);
    let (board, _) = block(&mut w, on_page("AddWhiteboardBlock", json!({})));
    let thread = |at: usize| {
        let thread = format!("t{}", at % 2);
        json!({ "environment": "desk", "thread": thread, "title": "Plan" })
    };
    let conversation = on_page("AddConversationBlock", json!({ "conversation": thread(0) }));
    let (chat, _) = block(&mut w, conversation);
    let site =
        |at: usize| json!({ "name": "CRM", "address": format!("https://{}.example", at % 2) });
    let (web, _) = block(&mut w, on_page("AddEmbed", json!({ "embed": site(0) })));
    let setup = |at: usize| {
        let style = LineStyle::default();
        json!({ "label": format!("Line {at}"), "formula": "1 + 1", "style": style })
    };
    let shape = |at: usize| Element {
        frame: Frame {
            x: at as f64,
            y: 0.0,
            width: 10.0,
            height: 10.0,
            rotation: 0.0,
        },
        color: InkColor::Text,
        width: 1,
        doc_page: 0,
        content: Content::Text {
            text: "Idea".into(),
        },
        binding: Binding::default(),
        replaces: None,
    };
    let draw = |add: Vec<Element>, change: Vec<ElementChange>| {
        on(
            "EditDrawing",
            &board,
            json!({ "add": add, "change": change, "remove": [] }),
        )
    };
    let Created::Elements(drawn) = created(&mut w, draw(vec![shape(0)], vec![])) else {
        panic!("an element")
    };
    let turns = vec![
        same("the same code typed and removed", |at| {
            let insert = one_of(at, ["x", ""]);
            on(
                "EditText",
                &code,
                json!({ "at": 0, "delete": at % 2, "insert": insert }),
            )
        }),
        same("the same language of code", |at| {
            on(
                "SetCodeLanguage",
                &code,
                json!({ "language": one_of(at, ["rust", "dart"]) }),
            )
        }),
        same("the same line of a Calculation", |at| {
            on("SetLine", &sum, json!({ "line": line, "setup": setup(at) }))
        }),
        pair(
            "a line added and removed",
            || on("AddLine", &sum, json!({ "line": setup(0) })),
            |line| on("RemoveLine", &sum, json!({ "line": line })),
        ),
        same("the same Chart", |at| {
            let setup = ChartSetup {
                source: Some(ChartSource::Table(table.clone())),
                group: Some(status.clone()),
                value: one_of(at, [ChartValue::Count, ChartValue::Sum(number.clone())]),
                ..ChartSetup::default()
            };
            on("SetChart", &chart, json!({ "setup": setup }))
        }),
        same("the same style of a drawing", |at| {
            let style = one_of(at, [DrawingStyle::Clean, DrawingStyle::HandDrawn]);
            on("SetDrawingStyle", &board, json!({ "style": style }))
        }),
        same("the same element moved", |at| {
            let shape = shape(at + 1);
            let change = ElementChange {
                id: drawn[0].clone(),
                frame: shape.frame,
                color: shape.color,
                width: shape.width,
                text: None,
                arrowhead: None,
                binding: shape.binding,
            };
            draw(vec![], vec![change])
        }),
        same("the same Block with another conversation", |at| {
            on(
                "SetConversation",
                &chat,
                json!({ "conversation": thread(at + 1) }),
            )
        }),
        same("the same Block with another web page", |at| {
            on("SetEmbed", &web, json!({ "embed": site(at + 1) }))
        }),
        same("the same height of a conversation", |at| {
            on(
                "SetConversationHeight",
                &chat,
                json!({ "height": 400 + at % 9 }),
            )
        }),
        pair(
            "a Block added and removed",
            || on_page("AddSection", json!({ "text": "Later" })),
            |view| on_page("RemoveView", json!({ "view": view })),
        ),
        pair(
            "a Chart added and removed",
            || on_page("AddChartBlock", json!({})),
            |view| on_page("RemoveViews", json!({ "first": view, "last": view })),
        ),
        pair(
            "the same Block split and joined",
            || on_page("BreakSection", json!({ "view": words, "at": 5 })),
            |view| on_page("JoinSection", json!({ "view": view })),
        ),
        same("the same conversation with another title", |at| {
            on(
                "FollowConversationTitle",
                &chat,
                json!({ "title": format!("Plan {at}") }),
            )
        }),
    ];
    repeated.all(w, turns);
}
