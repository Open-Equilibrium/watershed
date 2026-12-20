#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Applied, Binding, BlockId, Content, Element, Error, Frame, InkColor, MAX_BOARD_POINTS,
    MAX_POINTS, Mutation, PageId, Pen,
};

fn agreement() -> (Workspace, PageId, BlockId) {
    let (mut workspace, _, page) = private_page("Trip to Lisbon");
    let mut upload = workspace.begin_upload(&owner(), 7).unwrap();
    workspace.upload(&mut upload, b"%PDF-1.").unwrap();
    let attachment = workspace.finish_upload(upload).unwrap();
    let (pdf, _) = block(
        &mut workspace,
        Mutation::AddMediaBlock {
            id: None,
            page: page.clone(),
            after: None,
            name: "Rental agreement.pdf".into(),
            media_type: "application/pdf".into(),
            attachment: attachment.id,
        },
    );
    (workspace, page, pdf)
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
    let (mut workspace, page, pdf) = agreement();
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
