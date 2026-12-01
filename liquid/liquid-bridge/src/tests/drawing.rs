use super::workspace::{lisbon, mutation, on_block, open, query, query_on, views};
use crate::api::database::{BridgeCell, BridgeCellKind, BridgeFieldKind};
use crate::api::drawing::{
    BridgeAnchor, BridgeBinding, BridgeDrawingEdit, BridgeDrawingStyle, BridgeElement,
    BridgeElementChange, BridgeElementKind, BridgePen, BridgeShape,
};
use crate::api::media::BridgeMedia;
use crate::api::workspace::{
    BridgeBlockKind, BridgeMutation, BridgeMutationKind, BridgeQuery, BridgeQueryKind,
};

fn element(kind: BridgeElementKind) -> BridgeElement {
    BridgeElement {
        id: None,
        kind,
        x: 40.0,
        y: 66.0,
        w: 150.0,
        h: 70.0,
        rotation: 0.25,
        color: "data-1".into(),
        width: 1,
        doc_page: 0,
        pen: BridgePen::Ball,
        points: Vec::new(),
        shape: BridgeShape::Rectangle,
        seed: 0,
        arrowhead: false,
        corners: Vec::new(),
        text: String::new(),
        media: None,
        binding: BridgeBinding::default(),
        replaces: None,
    }
}

#[test]
fn a_whiteboard_s_elements_cross_whole_and_come_back_as_drawn() {
    let (_folder, workspace) = open("whiteboard");
    let (_, page, _, intro) = lisbon(&workspace);
    let added = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            after: Some(intro),
            ..mutation(BridgeMutationKind::AddWhiteboardBlock)
        })
        .unwrap();
    let block = added.block.clone().unwrap();
    let ink: Vec<u8> = [1.5f32, 2.0, 0.25, 3.0, 4.0, 0.75]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let drawn = vec![
        BridgeElement {
            pen: BridgePen::Brush,
            points: ink,
            ..element(BridgeElementKind::Stroke)
        },
        BridgeElement {
            shape: BridgeShape::Triangle,
            corners: vec![0.5, 0.0, 1.0, 1.0, 0.0, 1.0],
            seed: 4_000_000_000,
            ..element(BridgeElementKind::Shape)
        },
        BridgeElement {
            shape: BridgeShape::Line,
            arrowhead: true,
            w: -20.0,
            ..element(BridgeElementKind::Shape)
        },
        BridgeElement {
            text: "Lisbon".into(),
            color: "text".into(),
            ..element(BridgeElementKind::Text)
        },
    ];
    let edit = |whiteboard: BridgeDrawingEdit| BridgeMutation {
        drawing: Some(whiteboard),
        ..on_block(&page, &block, BridgeMutationKind::EditDrawing)
    };
    let applied = workspace
        .apply(edit(BridgeDrawingEdit {
            add: drawn.clone(),
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(applied.elements.len(), 4);
    let read = || {
        workspace
            .query(BridgeQuery {
                ..query_on(&page, &block, BridgeQueryKind::Drawing)
            })
            .unwrap()
            .drawing
            .unwrap()
    };
    let board = read();
    assert_eq!(board.style, BridgeDrawingStyle::HandDrawn);
    let expected: Vec<_> = drawn
        .into_iter()
        .zip(&applied.elements)
        .map(|(element, id)| BridgeElement {
            id: Some(id.clone()),
            ..element
        })
        .collect();
    assert_eq!(board.elements, expected);

    workspace
        .apply(edit(BridgeDrawingEdit {
            change: vec![BridgeElementChange {
                id: applied.elements[3].clone(),
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
                rotation: 0.0,
                color: "data-3".into(),
                width: 2,
                text: Some("Porto".into()),
                arrowhead: None,
                binding: BridgeBinding::default(),
            }],
            remove: vec![applied.elements[0].clone()],
            ..Default::default()
        }))
        .unwrap();
    workspace
        .apply(BridgeMutation {
            drawing_style: Some(BridgeDrawingStyle::Clean),
            ..on_block(&page, &block, BridgeMutationKind::SetDrawingStyle)
        })
        .unwrap();
    let board = read();
    assert_eq!(board.style, BridgeDrawingStyle::Clean);
    assert_eq!(board.elements.len(), 3);
    assert_eq!(board.elements[2].text, "Porto");
    assert_eq!(board.elements[2].color, "data-3");
    assert_eq!(
        views(&workspace, &page)[1].kind,
        BridgeBlockKind::Whiteboard
    );
}

#[test]
fn a_whiteboard_element_keeps_an_rgb_colour_and_an_extra_large_text() {
    let (_folder, workspace) = open("whiteboard");
    let (_, page, _, intro) = lisbon(&workspace);
    let added = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            after: Some(intro),
            ..mutation(BridgeMutationKind::AddWhiteboardBlock)
        })
        .unwrap();
    let block = added.block.clone().unwrap();
    let rgb = "#123456";
    workspace
        .apply(BridgeMutation {
            drawing: Some(BridgeDrawingEdit {
                add: vec![BridgeElement {
                    text: "Lisbon".into(),
                    color: rgb.into(),
                    width: 3,
                    ..element(BridgeElementKind::Text)
                }],
                ..Default::default()
            }),
            ..on_block(&page, &block, BridgeMutationKind::EditDrawing)
        })
        .unwrap();
    let board = workspace
        .query(query_on(&page, &block, BridgeQueryKind::Drawing))
        .unwrap()
        .drawing
        .unwrap();
    assert_eq!(board.elements[0].color, rgb);
    assert_eq!(board.elements[0].width, 3);
}

#[test]
fn a_file_cell_names_attachments_and_reads_their_sizes() {
    let (_folder, workspace) = open("file-cell");
    let (_, page, _, intro) = lisbon(&workspace);
    let block = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            after: Some(intro),
            text: Some("Bookings".into()),
            ..mutation(BridgeMutationKind::AddDatabaseBlock)
        })
        .unwrap()
        .block;
    let field = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            block: block.clone(),
            last: true,
            text: Some("Files".into()),
            field_kind: Some(BridgeFieldKind::File),
            ..mutation(BridgeMutationKind::AddField)
        })
        .unwrap()
        .field;
    let row = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            block: block.clone(),
            last: true,
            ..mutation(BridgeMutationKind::AddRow)
        })
        .unwrap()
        .row;
    let attachment = workspace.add_bytes(b"booking".to_vec()).unwrap();
    let file = BridgeMedia {
        name: "Hotel booking.eml".into(),
        media_type: "message/rfc822".into(),
        attachment,
        size: 0,
    };
    workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            block: block.clone(),
            row: row.clone(),
            field: field.clone(),
            cell: Some(BridgeCell {
                kind: BridgeCellKind::Files,
                text: None,
                number: 0.0,
                checked: false,
                files: vec![file.clone()],
                links: Vec::new(),
            }),
            ..mutation(BridgeMutationKind::SetCell)
        })
        .unwrap();
    let rows = workspace
        .query(BridgeQuery {
            page: Some(page.clone()),
            block: block.clone(),
            ..query(BridgeQueryKind::Rows)
        })
        .unwrap()
        .rows;
    let cell = rows[0]
        .cells
        .iter()
        .find(|cell| Some(&cell.field) == field.as_ref())
        .unwrap();
    assert_eq!(cell.value.kind, BridgeCellKind::Files);
    assert_eq!(
        cell.value.files,
        [BridgeMedia { size: 7, ..file }],
        "with its size from the attachment"
    );
}

#[test]
fn an_arrow_end_and_a_text_keep_their_bindings_until_changed() {
    let (_folder, workspace) = open("whiteboard");
    let (_, page, _, intro) = lisbon(&workspace);
    let added = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            after: Some(intro),
            ..mutation(BridgeMutationKind::AddWhiteboardBlock)
        })
        .unwrap();
    let block = added.block.clone().unwrap();
    let edit = |whiteboard: BridgeDrawingEdit| BridgeMutation {
        drawing: Some(whiteboard),
        ..on_block(&page, &block, BridgeMutationKind::EditDrawing)
    };
    let rectangle = workspace
        .apply(edit(BridgeDrawingEdit {
            add: vec![element(BridgeElementKind::Shape)],
            ..Default::default()
        }))
        .unwrap()
        .elements[0]
        .clone();
    let anchor = |x: f64, y: f64| BridgeAnchor {
        element: rectangle.clone(),
        x,
        y,
    };
    let arrow = BridgeElement {
        shape: BridgeShape::Line,
        arrowhead: true,
        binding: BridgeBinding {
            start: Some(anchor(1.0, 0.0)),
            ..Default::default()
        },
        ..element(BridgeElementKind::Shape)
    };
    let text = BridgeElement {
        text: "Lisbon".into(),
        binding: BridgeBinding {
            centred_in: Some(rectangle.clone()),
            ..Default::default()
        },
        ..element(BridgeElementKind::Text)
    };
    let applied = workspace
        .apply(edit(BridgeDrawingEdit {
            add: vec![arrow.clone(), text],
            ..Default::default()
        }))
        .unwrap();
    let read = || {
        workspace
            .query(BridgeQuery {
                ..query_on(&page, &block, BridgeQueryKind::Drawing)
            })
            .unwrap()
            .drawing
            .unwrap()
    };
    let board = read();
    assert_eq!(board.elements[1].binding.start, Some(anchor(1.0, 0.0)));
    assert_eq!(
        board.elements[2].binding.centred_in,
        Some(rectangle.clone())
    );
    assert!(
        workspace
            .apply(edit(BridgeDrawingEdit {
                add: vec![BridgeElement {
                    binding: BridgeBinding {
                        centred_in: Some(rectangle.clone()),
                        ..Default::default()
                    },
                    ..arrow
                }],
                ..Default::default()
            }))
            .is_err(),
        "an arrow is no text, so it cannot be centred in a shape"
    );

    workspace
        .apply(edit(BridgeDrawingEdit {
            change: vec![BridgeElementChange {
                id: applied.elements[0].clone(),
                x: 40.0,
                y: 66.0,
                w: 150.0,
                h: 70.0,
                rotation: 0.0,
                color: "data-1".into(),
                width: 1,
                text: None,
                arrowhead: Some(true),
                binding: BridgeBinding::default(),
            }],
            ..Default::default()
        }))
        .unwrap();
    assert_eq!(read().elements[1].binding, BridgeBinding::default());
    assert_eq!(read().elements[2].binding.centred_in, Some(rectangle));
}

#[test]
fn a_whiteboard_keeps_sticky_notes_and_pictures_as_drawn() {
    let (_folder, workspace) = open("whiteboard");
    let (_, page, _, intro) = lisbon(&workspace);
    let block = workspace
        .apply(BridgeMutation {
            page: Some(page.clone()),
            after: Some(intro),
            ..mutation(BridgeMutationKind::AddWhiteboardBlock)
        })
        .unwrap()
        .block
        .unwrap();
    let attachment = workspace.add_bytes(b"Lisbon at dusk".to_vec()).unwrap();
    let note = BridgeElement {
        text: "Porto".into(),
        color: "purple".into(),
        w: 160.0,
        h: 160.0,
        ..element(BridgeElementKind::Note)
    };
    let picture = BridgeElement {
        media: Some(BridgeMedia {
            name: "Dusk.png".into(),
            media_type: "image/png".into(),
            attachment: attachment.clone(),
            size: 0,
        }),
        ..element(BridgeElementKind::Image)
    };
    let applied = workspace
        .apply(BridgeMutation {
            drawing: Some(BridgeDrawingEdit {
                add: vec![note.clone(), picture],
                ..Default::default()
            }),
            ..on_block(&page, &block, BridgeMutationKind::EditDrawing)
        })
        .unwrap();
    let board = workspace
        .query(query_on(&page, &block, BridgeQueryKind::Drawing))
        .unwrap()
        .drawing
        .unwrap();
    assert_eq!(board.elements.len(), 2);
    assert_eq!(board.elements[0].kind, BridgeElementKind::Note);
    assert_eq!(board.elements[0].text, "Porto");
    assert_eq!(board.elements[0].color, "purple");
    assert_eq!(board.elements[1].kind, BridgeElementKind::Image);
    assert_eq!(
        board.elements[1].media,
        Some(BridgeMedia {
            name: "Dusk.png".into(),
            media_type: "image/png".into(),
            attachment,
            size: 14,
        }),
        "with its size from the attachment"
    );
    assert_eq!(board.elements[0].id, Some(applied.elements[0].clone()));
}
