#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Applied, Binding, BlockId, Content, DrawingStyle, Element, Error, Frame, InkColor,
    MAX_BOARD_POINTS, MAX_DOC_PAGES, MAX_DRAWING_ELEMENTS, MAX_DRAWING_POINTS, MAX_ELEMENTS,
    MAX_POINTS, Mutation, PageId, Pen, Shape,
};

fn agreement() -> (Workspace, PageId, BlockId, BlockId) {
    let (mut workspace, _, page) = private_page("Trip to Lisbon");
    let mut upload = workspace.begin_upload(&owner(), 7).unwrap();
    workspace.upload(&mut upload, b"%PDF-1.").unwrap();
    let attachment = workspace.finish_upload(upload).unwrap();
    let (pdf, _) = block(
        &mut workspace,
        Mutation::AddMediaBlock {
            page: page.clone(),
            after: None,
            name: "Rental agreement.pdf".into(),
            media_type: "application/pdf".into(),
            attachment: attachment.id,
        },
    );
    let (board, _) = block(
        &mut workspace,
        Mutation::AddWhiteboardBlock {
            page: page.clone(),
            after: None,
        },
    );
    (workspace, page, pdf, board)
}

fn mark(doc_page: u32, color: InkColor) -> Element {
    let points: Vec<u8> = [10.0f32, 20.0, 0.5, 200.0, 20.0, 0.5]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    Element {
        frame: Frame {
            x: 10.0,
            y: 20.0,
            width: 190.0,
            height: 0.0,
            rotation: 0.0,
        },
        color,
        width: 1,
        doc_page,
        content: Content::Stroke {
            pen: Pen::Highlighter,
            points,
        },
        binding: Binding::default(),
        replaces: None,
    }
}

fn box_on(doc_page: u32) -> Element {
    Element {
        frame: Frame {
            x: 1.0,
            y: 2.0,
            width: 3.0,
            height: 4.0,
            rotation: 0.0,
        },
        color: InkColor::Text,
        width: 1,
        doc_page,
        content: Content::Shape {
            shape: Shape::Rectangle,
            seed: 1,
        },
        binding: Binding::default(),
        replaces: None,
    }
}

fn draw(
    workspace: &mut Workspace,
    page: &PageId,
    block: &BlockId,
    add: Vec<Element>,
) -> Result<Applied, Error> {
    apply(
        workspace,
        Mutation::EditDrawing {
            page: page.clone(),
            block: block.clone(),
            add,
            change: Vec::new(),
            remove: Vec::new(),
        },
    )
}

#[test]
fn each_page_holds_the_board_caps_and_a_document_its_pages() {
    let (mut workspace, page, pdf, board) = agreement();
    draw(&mut workspace, &page, &pdf, vec![box_on(0); MAX_ELEMENTS]).unwrap();
    assert_eq!(
        draw(&mut workspace, &page, &pdf, vec![box_on(0)]),
        Err(Error::TooMany),
        "a page is full"
    );
    draw(&mut workspace, &page, &pdf, vec![box_on(1)]).expect("the next page is not");
    assert_eq!(
        draw(&mut workspace, &page, &pdf, vec![box_on(MAX_DOC_PAGES)]),
        Err(Error::WrongKind),
        "past the last page a document may hold ink on"
    );
    assert_eq!(
        draw(&mut workspace, &page, &board, vec![box_on(1)]),
        Err(Error::WrongKind),
        "a Whiteboard has one page"
    );
}

#[test]
fn a_document_holds_ten_boards_of_elements_in_all() {
    let (mut workspace, page, pdf, _) = agreement();
    let pages = (MAX_DRAWING_ELEMENTS / MAX_ELEMENTS) as u32;
    for doc_page in 0..pages {
        draw(
            &mut workspace,
            &page,
            &pdf,
            vec![box_on(doc_page); MAX_ELEMENTS],
        )
        .unwrap();
    }
    assert_eq!(
        draw(&mut workspace, &page, &pdf, vec![box_on(pages)]),
        Err(Error::TooMany)
    );
}

fn full_stroke(doc_page: u32) -> Element {
    let longest: Vec<u8> = (0..MAX_POINTS)
        .flat_map(|at| [at as f32, 1.0, 0.5])
        .flat_map(f32::to_le_bytes)
        .collect();
    Element {
        content: Content::Stroke {
            pen: Pen::Fountain,
            points: longest,
        },
        ..mark(doc_page, InkColor::Text)
    }
}

#[test]
fn a_document_holds_ten_boards_of_points_in_all_and_a_read_stays_within_one_board() {
    let (mut workspace, page, pdf, _) = agreement();
    let pages = (MAX_DRAWING_POINTS / MAX_BOARD_POINTS) as u32;
    let strokes = MAX_BOARD_POINTS / MAX_POINTS;
    for doc_page in 0..pages {
        draw(
            &mut workspace,
            &page,
            &pdf,
            vec![full_stroke(doc_page); strokes],
        )
        .unwrap();
    }
    assert_eq!(
        draw(
            &mut workspace,
            &page,
            &pdf,
            vec![mark(pages, InkColor::Text)]
        ),
        Err(Error::TooMany)
    );

    let read = workspace.drawing(&page, &pdf, 0..2).unwrap().unwrap();
    let points: usize = read
        .elements
        .iter()
        .map(|(_, element)| match &element.content {
            Content::Stroke { points, .. } => points.len() / 12,
            _ => 0,
        })
        .sum();
    assert!(
        points <= MAX_BOARD_POINTS,
        "one read carries at most a board's points, not {points}"
    );
}

fn noisy_stroke(doc_page: u32, seed: &mut u32) -> Element {
    let points: Vec<u8> = (0..MAX_POINTS * 3)
        .flat_map(|_| {
            *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f32::from_bits(*seed & 0xBFFF_FFFF).to_le_bytes()
        })
        .collect();
    Element {
        content: Content::Stroke {
            pen: Pen::Fountain,
            points,
        },
        ..mark(doc_page, InkColor::Text)
    }
}

#[test]
fn a_page_document_is_refused_past_its_byte_cap() {
    let (mut workspace, page, pdf, _) = agreement();
    let strokes = MAX_BOARD_POINTS / MAX_POINTS;
    let mut seed = 7;
    let mut outcomes = Vec::new();
    for doc_page in 0..6 {
        let add: Vec<Element> = (0..strokes)
            .map(|_| noisy_stroke(doc_page, &mut seed))
            .collect();
        outcomes.push(draw(&mut workspace, &page, &pdf, add));
    }
    assert!(
        outcomes[..5].iter().all(Result::is_ok),
        "five boards of random points fit in 64 MiB"
    );
    assert_eq!(outcomes[5], Err(Error::TooLarge));
}

#[test]
fn actions_recorded_under_the_whiteboard_names_still_read() {
    let stored = r#"{"EditWhiteboard":{"page":"p","block":"b","add":[],"change":[],"remove":[]}}"#;
    let read: Mutation = serde_json::from_str(stored).unwrap();
    assert!(matches!(read, Mutation::EditDrawing { .. }));
    let stored = r#"{"SetWhiteboardStyle":{"page":"p","block":"b","style":"Clean"}}"#;
    let read: Mutation = serde_json::from_str(stored).unwrap();
    assert!(matches!(
        read,
        Mutation::SetDrawingStyle {
            style: DrawingStyle::Clean,
            ..
        }
    ));
}
