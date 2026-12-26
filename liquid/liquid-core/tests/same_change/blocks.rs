use super::*;
use liquid_core::{
    Binding, ChartSetup, ChartSource, ChartValue, Content, ConversationThread, Created,
    DrawingStyle, Element, ElementChange, Frame, InkColor, LineSetup, LineStyle, Mutation as M,
    SectionEdit, TextStyle,
};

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
    let turn = M::TurnIntoCode {
        page: page.clone(),
        view: typed,
        at: 0,
        id: None,
    };
    let (code, _) = block(&mut w, turn);
    let (sum, line) = calculation(&mut w, page);
    let chart = chart_block(&mut w, page);
    let whiteboard = M::AddWhiteboardBlock {
        page: page.clone(),
        after: None,
        id: None,
    };
    let (board, _) = block(&mut w, whiteboard);
    let thread = |at: usize| ConversationThread {
        address: None,
        environment: "desk".into(),
        thread: format!("t{}", at % 2),
        title: "Plan".into(),
    };
    let conversation = M::AddConversationBlock {
        page: page.clone(),
        after: None,
        id: None,
        conversation: Some(thread(0)),
    };
    let (chat, _) = block(&mut w, conversation);
    let setup = |at: usize| LineSetup {
        label: format!("Line {at}"),
        formula: "1 + 1".into(),
        style: LineStyle::default(),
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
    let draw = |add, change, remove| M::EditDrawing {
        page: page.clone(),
        block: board.clone(),
        add,
        change,
        remove,
    };
    let Created::Elements(drawn) = created(&mut w, draw(vec![shape(0)], vec![], vec![])) else {
        panic!("an element")
    };
    let turns: Vec<(&str, Turn)> = vec![
        ("the same code typed and removed", {
            Box::new(|at, _| M::EditText {
                page: page.clone(),
                block: code.clone(),
                at: 0,
                delete: at % 2,
                insert: one_of(at, ["x", ""]).into(),
            })
        }),
        ("the same language of code", {
            Box::new(|at, _| M::SetCodeLanguage {
                page: page.clone(),
                block: code.clone(),
                language: one_of(at, ["rust", "dart"]).into(),
            })
        }),
        ("the same line of a Calculation", {
            Box::new(|at, _| M::SetLine {
                page: page.clone(),
                block: sum.clone(),
                line: line.clone(),
                setup: setup(at),
            })
        }),
        ("a line added and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Line(line))) => M::RemoveLine {
                    page: page.clone(),
                    block: sum.clone(),
                    line: line.clone(),
                },
                _ => M::AddLine {
                    page: page.clone(),
                    block: sum.clone(),
                    after: None,
                    line: setup(at),
                },
            })
        }),
        ("the same Chart", {
            Box::new(|at, _| M::SetChart {
                page: page.clone(),
                block: chart.clone(),
                setup: ChartSetup {
                    source: Some(ChartSource::Table(table.clone())),
                    group: Some(status.clone()),
                    value: one_of(at, [ChartValue::Count, ChartValue::Sum(number.clone())]),
                    ..ChartSetup::default()
                },
            })
        }),
        ("the same style of a drawing", {
            Box::new(|at, _| M::SetDrawingStyle {
                page: page.clone(),
                block: board.clone(),
                style: one_of(at, [DrawingStyle::Clean, DrawingStyle::HandDrawn]),
            })
        }),
        ("the same element moved", {
            Box::new(|at, _| {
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
                draw(vec![], vec![change], vec![])
            })
        }),
        ("the same Block with another conversation", {
            Box::new(|at, _| M::SetConversation {
                page: page.clone(),
                block: chat.clone(),
                conversation: thread(at + 1),
            })
        }),
        ("the same height of a conversation", {
            Box::new(|at, _| M::SetConversationHeight {
                page: page.clone(),
                block: chat.clone(),
                height: 400 + at as u16 % 9,
            })
        }),
        ("a Block added and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Block { view, .. })) => M::RemoveView {
                    page: page.clone(),
                    view: view.clone(),
                },
                _ => M::AddSection {
                    page: page.clone(),
                    after: None,
                    text: "Later".into(),
                    id: None,
                },
            })
        }),
        ("a Chart added and removed", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Block { view, .. })) => M::RemoveViews {
                    page: page.clone(),
                    first: view.clone(),
                    last: view.clone(),
                },
                _ => M::AddChartBlock {
                    page: page.clone(),
                    after: None,
                    id: None,
                },
            })
        }),
        ("the same Block split and joined", {
            Box::new(|at, made| match (at % 2, made) {
                (1, Some(Created::Block { view, .. })) => M::JoinSection {
                    page: page.clone(),
                    view: view.clone(),
                },
                _ => M::BreakSection {
                    page: page.clone(),
                    view: words.clone(),
                    at: 5,
                    id: None,
                },
            })
        }),
        ("the same conversation with another title", {
            Box::new(|at, _| M::FollowConversationTitle {
                page: page.clone(),
                block: chat.clone(),
                title: format!("Plan {at}"),
            })
        }),
    ];
    repeated.all(w, turns);
}
