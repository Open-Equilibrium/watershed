use super::workspace::{lisbon, mutation, on_block, open, query, query_on, text, views};
use crate::api::calculation::{BridgeLineSetup, BridgeLineStyle, BridgeValueKind};
use crate::api::workspace::{
    BridgeBlockKind, BridgeMutation, BridgeMutationKind, BridgeQuery, BridgeQueryKind,
    BridgeResource, BridgeResourceKind,
};

fn setup(label: &str, formula: &str, style: BridgeLineStyle) -> Option<BridgeLineSetup> {
    Some(BridgeLineSetup {
        label: label.into(),
        formula: formula.into(),
        style,
    })
}

#[test]
fn a_calculation_block_s_lines_cross_and_come_back_computed() {
    let (_folder, workspace) = open("calculation");
    let (_, page, _, intro) = lisbon(&workspace);
    let block = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            after: Some(intro),
            ..mutation(BridgeMutationKind::AddCalculationBlock)
        })
        .unwrap()
        .block
        .unwrap();
    assert_eq!(
        views(&workspace, &page)[1].kind,
        BridgeBlockKind::Calculation
    );
    let read = || {
        workspace
            .query(BridgeQuery {
                ..query_on(&page, &block, BridgeQueryKind::Calculation)
            })
            .unwrap()
            .lines
    };
    let first = read()[0].id.clone();
    let edit = |kind, line: Option<String>, after: Option<String>, setup| {
        workspace.apply(BridgeMutation {
            line,
            after,
            line_setup: setup,
            ..on_block(&page, &block, kind)
        })
    };
    edit(
        BridgeMutationKind::SetLine,
        Some(first.clone()),
        None,
        setup("Flights", "420", BridgeLineStyle::Plain),
    )
    .unwrap();
    let reference = format!("{{{page}.{block}.{first}}}");
    let total = edit(
        BridgeMutationKind::AddLine,
        None,
        Some(first.clone()),
        setup(
            "Per person",
            &format!("{reference} / 2"),
            BridgeLineStyle::Total,
        ),
    )
    .unwrap()
    .line
    .unwrap();
    edit(
        BridgeMutationKind::AddLine,
        None,
        Some(total.clone()),
        setup("Note", "\"to pay\"", BridgeLineStyle::Plain),
    )
    .unwrap();
    let lines = read();
    let shown: Vec<_> = lines
        .iter()
        .map(|line| {
            (
                line.label.as_str(),
                line.value.as_str(),
                line.kind,
                line.style,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (
                "Flights",
                "420",
                BridgeValueKind::Number,
                BridgeLineStyle::Plain
            ),
            (
                "Per person",
                "210",
                BridgeValueKind::Number,
                BridgeLineStyle::Total
            ),
            (
                "Note",
                "to pay",
                BridgeValueKind::Text,
                BridgeLineStyle::Plain
            ),
        ]
    );
    assert_eq!(lines[1].formula, format!("{reference} / 2"));
    assert_eq!(lines[1].references, [Some("Flights".to_string())]);

    assert_eq!(
        edit(
            BridgeMutationKind::SetLine,
            Some(total.clone()),
            None,
            setup("Per person", "1 +", BridgeLineStyle::Total),
        ),
        Err("the formula can't be read from character 4".into())
    );
    edit(BridgeMutationKind::RemoveLine, Some(first), None, None).unwrap();
    let lines = read();
    assert_eq!(
        (lines.len(), lines[0].value.as_str(), lines[0].kind),
        (2, "#REF!", BridgeValueKind::Error)
    );
    assert!(
        edit(BridgeMutationKind::SetLine, Some(total), None, None).is_err(),
        "a line needs its label, formula and style"
    );
}

#[test]
fn a_chart_s_setup_crosses_and_its_points_come_back() {
    use crate::api::chart::{BridgeChartKind, BridgeChartSetup, BridgeChartValue};
    let (_folder, workspace) = open("chart");
    let (_, page, _, intro) = lisbon(&workspace);
    let report = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            after: Some(intro.clone()),
            ..mutation(BridgeMutationKind::AddCalculationBlock)
        })
        .unwrap()
        .block
        .unwrap();
    let first = workspace
        .query(BridgeQuery {
            page: Some(page.clone()),
            block: Some(report.clone()),
            ..query(BridgeQueryKind::Calculation)
        })
        .unwrap()
        .lines[0]
        .id
        .clone();
    workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            block: Some(report.clone()),
            line: Some(first),
            line_setup: setup("Flights", "420", BridgeLineStyle::Plain),
            ..mutation(BridgeMutationKind::SetLine)
        })
        .unwrap();
    let chart = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            after: Some(intro),
            ..mutation(BridgeMutationKind::AddChartBlock)
        })
        .unwrap()
        .block
        .unwrap();
    let drawn = BridgeChartSetup {
        kind: BridgeChartKind::Pie,
        table: None,
        page: Some(page.clone()),
        block: Some(report),
        source: None,
        group: None,
        value: BridgeChartValue::Count,
        field: None,
    };
    workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            block: Some(chart.clone()),
            chart: Some(drawn.clone()),
            ..mutation(BridgeMutationKind::SetChart)
        })
        .unwrap();
    let answer = workspace
        .query(BridgeQuery {
            page: Some(page.clone()),
            block: Some(chart),
            ..query(BridgeQueryKind::Chart)
        })
        .unwrap();
    assert_eq!(
        answer.follows,
        [BridgeResource {
            kind: BridgeResourceKind::Block,
            area: None,
            page: Some(page.clone()),
            block: drawn.block.clone(),
        }]
    );
    let read = answer.chart.unwrap();
    assert_eq!(read.setup, drawn);
    assert_eq!(
        read.points
            .iter()
            .map(|point| (point.label.as_str(), point.value))
            .collect::<Vec<_>>(),
        [("Flights", 420.0)]
    );
    assert!(
        views(&workspace, &page)
            .iter()
            .any(|view| view.kind == BridgeBlockKind::Chart)
    );
}

#[test]
fn a_math_block_crosses_as_its_latex() {
    let (_folder, workspace) = open("math");
    let (_, page, block, view) = lisbon(&workspace);
    let math = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            view: Some(view),
            ..mutation(BridgeMutationKind::TurnIntoMath)
        })
        .unwrap()
        .block
        .unwrap();
    let latex = workspace
        .query(BridgeQuery {
            ..query_on(&page, &math, BridgeQueryKind::Math)
        })
        .unwrap()
        .text;
    assert_eq!(latex.as_deref(), Some("Five days"));
    assert_eq!(text(&workspace, &page, &block), None);
    assert_eq!(views(&workspace, &page)[0].kind, BridgeBlockKind::Math);
}
