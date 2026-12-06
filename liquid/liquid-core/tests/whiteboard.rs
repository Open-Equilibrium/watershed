#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Applied, AreaId, Attachment, AttachmentId, Binding, BlockId, Content, Created, Drawing,
    Element, ElementChange, ElementId, Error, Frame, InkColor, MAX_BOARD_POINTS, MAX_ELEMENTS,
    MAX_POINTS, Media, Mutation, PageId, Pen, Purge, Shape,
};

struct Board {
    workspace: Workspace,
    area: AreaId,
    page: PageId,
    block: BlockId,
}

impl Board {
    fn new() -> Self {
        let mut workspace = workspace();
        let Created::Area(area) = created(
            &mut workspace,
            Mutation::CreateArea {
                name: "Personal".into(),
            },
        ) else {
            panic!("an area")
        };
        let Created::Page(page) = created(
            &mut workspace,
            Mutation::CreatePage {
                area: area.clone(),
                parent: None,
                title: "Trip to Lisbon".into(),
            },
        ) else {
            panic!("a Page")
        };
        let Created::Block { block, .. } = created(
            &mut workspace,
            Mutation::AddWhiteboardBlock {
                page: page.clone(),
                after: None,
            },
        ) else {
            panic!("a Whiteboard Block")
        };
        Self {
            workspace,
            area,
            page,
            block,
        }
    }

    fn edit(
        &mut self,
        add: Vec<Element>,
        change: Vec<ElementChange>,
        remove: Vec<ElementId>,
    ) -> Result<Applied, Error> {
        apply(
            &mut self.workspace,
            Mutation::EditDrawing {
                page: self.page.clone(),
                block: self.block.clone(),
                add,
                change,
                remove,
            },
        )
    }

    fn add(&mut self, add: Vec<Element>) -> Vec<ElementId> {
        let Some(Created::Elements(ids)) = self.edit(add, vec![], vec![]).unwrap().created else {
            panic!("elements")
        };
        ids
    }

    fn drawing(&mut self) -> Drawing {
        let drawing = self.workspace.drawing(&self.page, &self.block, 0..1);
        drawing.unwrap().unwrap()
    }

    fn elements(&mut self) -> Vec<(ElementId, Element)> {
        self.drawing().elements
    }
}

fn points(points: &[(f32, f32, f32)]) -> Vec<u8> {
    points
        .iter()
        .flat_map(|&(x, y, pressure)| [x, y, pressure])
        .flat_map(f32::to_le_bytes)
        .collect()
}

fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
    Frame {
        x,
        y,
        width,
        height,
        rotation: 0.0,
    }
}

fn stroke(xs: &[f32]) -> Element {
    let drawn: Vec<_> = xs.iter().map(|x| (*x, 10.0, 0.5)).collect();
    let span = f64::from(xs[xs.len() - 1] - xs[0]);
    Element {
        frame: frame(f64::from(xs[0]), 10.0, span, 0.0),
        color: InkColor::Data3,
        width: 1,
        doc_page: 0,
        content: Content::Stroke {
            pen: Pen::Fountain,
            points: points(&drawn),
        },
        binding: Binding::default(),
        replaces: None,
    }
}

fn rectangle() -> Element {
    Element {
        frame: frame(40.0, 66.0, 150.0, 70.0),
        color: InkColor::Data1,
        width: 1,
        doc_page: 0,
        content: Content::Shape {
            shape: Shape::Rectangle,
            seed: 7,
        },
        binding: Binding::default(),
        replaces: None,
    }
}

#[test]
fn elements_are_checked_before_they_are_written() {
    let mut board = Board::new();
    let mut odd = stroke(&[1.0, 2.0]);
    odd.content = Content::Stroke {
        pen: Pen::Ball,
        points: vec![0; 13],
    };
    let mut nowhere = rectangle();
    nowhere.frame.x = f64::NAN;
    let mut thick = rectangle();
    thick.width = 3;
    let mut corners = rectangle();
    corners.content = Content::Shape {
        shape: Shape::Triangle {
            corners: [0.5, 0.0, 1.0, 1.0, 0.0, 2.0],
        },
        seed: 1,
    };
    for (element, why) in [
        (odd, "12 bytes a point"),
        (nowhere, "a NaN frame"),
        (thick, "a width of 3"),
        (corners, "a triangle's corners lie in its frame"),
    ] {
        let refused = board.edit(vec![element], vec![], vec![]);
        assert_eq!(refused, Err(Error::WrongKind), "{why}");
    }
    let long: Vec<f32> = (0..=MAX_POINTS).map(|x| x as f32).collect();
    let refused = board.edit(vec![stroke(&long)], vec![], vec![]);
    assert_eq!(refused, Err(Error::TooMany));
    let text_block = Mutation::EditText {
        page: board.page.clone(),
        block: board.block.clone(),
        at: 0,
        delete: 0,
        insert: "x".into(),
    };
    let refused = apply(&mut board.workspace, text_block);
    assert_eq!(refused, Err(Error::NotFound));
    let section = splice(&board.page, &board.block, 1, 0, "x");
    assert_eq!(apply(&mut board.workspace, section), Err(Error::NotFound));
    assert!(board.elements().is_empty(), "nothing written");
}

#[test]
fn a_board_holds_a_bounded_number_of_elements_and_points() {
    let mut board = Board::new();
    board.add(vec![rectangle(); MAX_ELEMENTS - 1]);
    board.add(vec![rectangle()]);
    let refused = board.edit(vec![rectangle()], vec![], vec![]);
    assert_eq!(refused, Err(Error::TooMany));

    let mut board = Board::new();
    let longest: Vec<f32> = (0..MAX_POINTS).map(|x| x as f32).collect();
    board.add(vec![stroke(&longest); MAX_BOARD_POINTS / MAX_POINTS]);
    let refused = board.edit(vec![stroke(&[1.0])], vec![], vec![]);
    assert_eq!(refused, Err(Error::TooMany));
}

#[test]
fn an_element_stored_before_bindings_existed_reads_as_unbound() {
    let stored: Element = serde_json::from_str(
        r#"{"color":"Data1","content":{"Shape":{"seed":7,"shape":"Rectangle"}},"doc_page":0,"frame":{"height":70.0,"rotation":0.0,"width":150.0,"x":40.0,"y":66.0},"width":1}"#,
    )
    .unwrap();
    assert_eq!(stored, rectangle());

    let stored: ElementChange = serde_json::from_str(
        r#"{"arrowhead":null,"color":"Data1","frame":{"height":70.0,"rotation":0.0,"width":150.0,"x":40.0,"y":66.0},"id":"00000000000000000000000000000000","text":null,"width":1}"#,
    )
    .unwrap();
    assert_eq!(
        stored,
        ElementChange {
            id: ElementId::parse(&"0".repeat(32)).unwrap(),
            frame: frame(40.0, 66.0, 150.0, 70.0),
            color: InkColor::Data1,
            width: 1,
            text: None,
            arrowhead: None,
            binding: Binding::default(),
        }
    );
}

fn attach(workspace: &mut Workspace, file: &[u8]) -> Attachment {
    let mut upload = workspace.begin_upload(&owner(), file.len() as u64).unwrap();
    workspace.upload(&mut upload, file).unwrap();
    workspace.finish_upload(upload).unwrap()
}

fn picture(attachment: &AttachmentId) -> Element {
    Element {
        frame: frame(10.0, 20.0, 300.0, 200.0),
        color: InkColor::Text,
        width: 1,
        doc_page: 0,
        content: Content::Image {
            media: Media {
                name: "Lisbon.png".into(),
                media_type: "image/png".into(),
                attachment: attachment.clone(),
                size: 0,
            },
        },
        binding: Binding::default(),
        replaces: None,
    }
}

#[test]
fn a_purge_forgets_only_the_images_no_element_or_other_page_still_uses() {
    let mut board = Board::new();
    let shared = attach(&mut board.workspace, b"shared picture");
    let alive = attach(&mut board.workspace, b"picture on the board");
    let removed = attach(&mut board.workspace, b"picture erased from the board");
    let ids = board.add(vec![
        picture(&shared.id),
        picture(&alive.id),
        picture(&removed.id),
    ]);
    board.edit(vec![], vec![], vec![ids[2].clone()]).unwrap();
    let Created::Page(other) = created(
        &mut board.workspace,
        Mutation::CreatePage {
            area: board.area.clone(),
            parent: None,
            title: "Porto".into(),
        },
    ) else {
        panic!("a Page")
    };
    block(
        &mut board.workspace,
        Mutation::AddMediaBlock {
            page: other,
            after: None,
            name: "shared.png".into(),
            media_type: "image/png".into(),
            attachment: shared.id.clone(),
        },
    );
    board
        .workspace
        .purge(&owner(), &Purge::Page(board.page.clone()))
        .unwrap();
    for kept in [&shared, &alive] {
        assert_eq!(
            board.workspace.attachment_size(&kept.id).unwrap(),
            Some(kept.size)
        );
    }
    assert_eq!(board.workspace.attachment_size(&removed.id).unwrap(), None);
}
