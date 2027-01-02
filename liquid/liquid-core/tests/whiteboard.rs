use crate::common;

use common::*;
use liquid_core::{
    Binding, Content, Element, ElementChange, ElementId, Error, Frame, InkColor, MAX_POINTS,
    Mutation, Pen, Shape,
};

fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
    Frame {
        x,
        y,
        width,
        height,
        rotation: 0.0,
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
    let (mut w, _, page) = private_page("Lisbon");
    let block = block(
        &mut w,
        Mutation::AddWhiteboardBlock {
            id: None,
            page: page.clone(),
            after: None,
        },
    )
    .0;
    let add = |element| Mutation::EditDrawing {
        page: page.clone(),
        block: block.clone(),
        add: vec![element],
        change: vec![],
        remove: vec![],
    };
    let stroke = |points| Element {
        content: Content::Stroke {
            pen: Pen::Ball,
            points,
        },
        ..rectangle()
    };
    let odd = stroke(vec![0; 13]);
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
        let refused = apply(&mut w, add(element));
        assert_eq!(refused, Err(Error::WrongKind), "{why}");
    }
    let refused = apply(&mut w, add(stroke(vec![0; (MAX_POINTS + 1) * 12])));
    assert_eq!(refused, Err(Error::TooMany));
    let text_block = Mutation::EditText {
        page: page.clone(),
        block: block.clone(),
        at: 0,
        delete: 0,
        insert: "x".into(),
    };
    let refused = apply(&mut w, text_block);
    assert_eq!(refused, Err(Error::NotFound));
    let section = splice(&page, &block, 1, 0, "x");
    assert_eq!(apply(&mut w, section), Err(Error::NotFound));
    let read = |w: &mut Workspace| w.drawing(&page, &block, 0..1).unwrap().unwrap().elements;
    assert!(read(&mut w).is_empty());
    let valid = stroke(
        [1.0_f32, 2.0, 0.5]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect(),
    );
    apply(&mut w, add(valid.clone())).unwrap();
    assert_eq!(read(&mut w)[0].1, valid);
}

#[test]
fn replacing_a_bound_line_preserves_layer_order_and_undo_restores_the_binding() {
    use liquid_core::{Anchor, DrawingStyle};
    let (mut w, _, page) = private_page("Plan");
    let board = block(
        &mut w,
        Mutation::AddWhiteboardBlock {
            id: None,
            page: page.clone(),
            after: None,
        },
    )
    .0;
    let read = |w: &mut Workspace| w.drawing(&page, &board, 0..1).unwrap().unwrap();
    let edit = |add, change, remove| Mutation::EditDrawing {
        page: page.clone(),
        block: board.clone(),
        add,
        change,
        remove,
    };
    apply(
        &mut w,
        Mutation::SetDrawingStyle {
            page: page.clone(),
            block: board.clone(),
            style: DrawingStyle::Clean,
        },
    )
    .unwrap();
    let shape = |shape| Content::Shape { shape, seed: 42 };
    let elements = [
        (InkColor::Yellow, shape(Shape::Ellipse)),
        (
            InkColor::Rgb {
                red: 15,
                green: 0,
                blue: 254,
            },
            shape(Shape::Line { arrowhead: false }),
        ),
        (
            InkColor::Blue,
            shape(Shape::Triangle {
                corners: [0., 0., 1., 0., 0.5, 1.],
            }),
        ),
        (
            InkColor::Pink,
            Content::Text {
                text: "Before".into(),
            },
        ),
    ]
    .map(|(color, content)| Element {
        color,
        content,
        ..rectangle()
    });
    apply(&mut w, edit(elements.to_vec(), vec![], vec![])).unwrap();
    let drawing = read(&mut w);
    assert_eq!(drawing.style, DrawingStyle::Clean);
    assert!(drawing.elements.iter().map(|(_, e)| e).eq(&elements));
    let id = |i: usize| drawing.elements[i].0.clone();
    let change = |i| ElementChange {
        doc_page: None,
        id: id(i),
        frame: frame(1., 2., 3., 4.),
        color: InkColor::Blue,
        width: 2,
        text: None,
        arrowhead: None,
        binding: Binding::default(),
    };
    let anchor = |i| {
        Some(Anchor {
            target: id(i),
            x: 0.25,
            y: 0.75,
        })
    };
    let mut line = change(1);
    line.arrowhead = Some(true);
    line.binding.start = anchor(0);
    line.binding.end = anchor(2);
    let mut label = change(3);
    label.binding.centred_in = Some(id(0));
    label.text = Some("After".into());
    let mut invalid = line.clone();
    invalid.id = id(0);
    assert_eq!(
        apply(&mut w, edit(vec![], vec![label.clone(), invalid], vec![])),
        Err(Error::WrongKind)
    );
    assert_eq!(read(&mut w), drawing);
    apply(
        &mut w,
        edit(vec![], vec![line.clone(), label.clone()], vec![]),
    )
    .unwrap();
    let bound = read(&mut w);
    assert_eq!(bound.elements[1].1.binding, line.binding);
    assert_eq!(
        bound.elements[1].1.content,
        shape(Shape::Line { arrowhead: true })
    );
    assert_eq!(bound.elements[3].1.binding, label.binding);
    assert_eq!(
        bound.elements[3].1.content,
        Content::Text {
            text: "After".into()
        }
    );
    let replace = Element {
        replaces: Some(id(1)),
        ..rectangle()
    };
    apply(&mut w, edit(vec![replace; 2], vec![change(3)], vec![id(1)])).unwrap();
    let result = read(&mut w).elements;
    assert_eq!(result.len(), elements.len() + 1);
    assert_eq!(result[0].0, id(0));
    assert_eq!(result[3].0, id(2));
    assert_eq!(result[4].1.binding, Binding::default());
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(read(&mut w), bound);
}

#[test]
fn a_replacement_stays_below_a_removed_neighbour_that_returns() {
    for _ in 0..6 {
        let (mut w, _, page) = private_page("Lisbon");
        let add = Mutation::AddWhiteboardBlock {
            id: None,
            page: page.clone(),
            after: None,
        };
        let board = block(&mut w, add).0;
        let edit = |add, remove| Mutation::EditDrawing {
            page: page.clone(),
            block: board.clone(),
            add,
            change: vec![],
            remove,
        };
        let shown = |w: &mut Workspace| -> Vec<ElementId> {
            let elements = w.drawing(&page, &board, 0..1).unwrap().unwrap().elements;
            elements.into_iter().map(|(id, _)| id).collect()
        };
        apply(&mut w, edit(vec![rectangle(); 3], vec![])).unwrap();
        let [low, middle, high] = shown(&mut w).try_into().unwrap();
        let removed = apply(&mut w, edit(vec![], vec![middle.clone()])).unwrap();
        let part = Element {
            replaces: Some(low.clone()),
            ..rectangle()
        };
        apply(&mut w, edit(vec![part.clone(), part], vec![low])).unwrap();
        let [one, other, _] = shown(&mut w).try_into().unwrap();
        w.revert(&owner(), &[removed.action]).unwrap();
        assert_eq!(shown(&mut w), [one, other, middle, high]);
    }
}

#[test]
fn restoring_lists_the_drawing_and_later_sentence_it_removes() {
    let (mut w, _, page) = private_page("Plan");
    let (text, _) = section(&mut w, &page, None, "Plan.");
    let (board, _) = block(
        &mut w,
        Mutation::AddWhiteboardBlock {
            id: None,
            page: page.clone(),
            after: None,
        },
    );
    let then = latest(&mut w);
    apply(&mut w, splice(&page, &text, 5, 0, " Later sentence.")).unwrap();
    apply(
        &mut w,
        Mutation::EditDrawing {
            page: page.clone(),
            block: board.clone(),
            add: vec![rectangle()],
            change: vec![],
            remove: vec![],
        },
    )
    .unwrap();
    let liquid_core::Restored::Asks(list) = w
        .restore_told(&owner(), (&page, &then), false, None)
        .unwrap()
    else {
        panic!()
    };
    let change = |id| {
        list.changes
            .iter()
            .find(|c| c.place.block.as_ref() == Some(id))
            .unwrap()
    };
    assert!(
        change(&text)
            .before
            .as_deref()
            .unwrap()
            .contains("Later sentence")
    );
    let drawing = change(&board);
    assert!(drawing.before.as_deref().unwrap().starts_with('1'));
    assert!(drawing.after.as_deref().unwrap().starts_with('0'));
}

#[test]
fn a_waiting_removal_keeps_an_edited_shape() {
    let (mut w, _, page) = private_page("Plan");
    let agent = scribe(&mut w, liquid_core::Template::CanSuggest);
    let (board, view) = block(
        &mut w,
        Mutation::AddWhiteboardBlock {
            id: None,
            page: page.clone(),
            after: None,
        },
    );
    let edit = |add, change, remove| Mutation::EditDrawing {
        page: page.clone(),
        block: board.clone(),
        add,
        change,
        remove,
    };
    apply(&mut w, edit(vec![rectangle()], vec![], vec![])).unwrap();
    let id = w
        .drawing(&page, &board, 0..1)
        .unwrap()
        .unwrap()
        .elements
        .remove(0)
        .0;
    let removals = [
        edit(vec![], vec![], vec![id.clone()]),
        remove_view(&page, &view),
    ];
    let waiting = removals.map(|change| {
        let proposed = apply_as(&mut w, &agent, change).unwrap();
        id_of!(Proposal, proposed.created.unwrap())
    });
    let change = ElementChange {
        id,
        doc_page: None,
        frame: rectangle().frame,
        color: InkColor::Pink,
        width: 1,
        text: None,
        arrowhead: None,
        binding: Binding::default(),
    };
    apply(&mut w, edit(vec![], vec![change], vec![])).unwrap();
    w = Workspace::open(w.into_store()).unwrap();
    for proposal in waiting {
        assert!(matches!(
            w.approve(&owner(), &liquid_core::Permission::Owner, &proposal),
            Err(Error::Refused(_))
        ));
    }
}
