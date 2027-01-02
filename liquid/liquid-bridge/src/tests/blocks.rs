use liquid_core::{
    ChartKind, Conversation, ConversationThread, DrawingStyle, LineSetup, LineStyle, Pen,
};

use super::space::{Space, mutation, query};
use crate::api::calculation::{BridgeValueKind, typed_formula};
use crate::api::chart::{BridgeChartSetup, BridgeChartValue};
use crate::api::database::BridgeGroupUnit;
use crate::api::drawing::{
    BridgeAnchor, BridgeBinding, BridgeDrawing, BridgeDrawingEdit, BridgeElement,
    BridgeElementChange, BridgeElementKind, BridgeShape,
};
use crate::api::media::BridgeMedia;
use crate::api::workspace::{BridgeApplied, BridgeResourceKind};

#[test]
fn submission_checks_the_resolved_expression() {
    let names = vec![("Revenue".into(), format!("{{{}}}", "a".repeat(32)))];
    assert!(
        typed_formula("Revenue+".into(), names.clone(), true)
            .1
            .is_some()
    );
    assert!(typed_formula("Revenue+1".into(), names, true).1.is_none());
}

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
        pen: Pen::Ball,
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

struct Board {
    space: Space,
    block: String,
}

impl Board {
    fn new(name: &str) -> Self {
        let space = Space::new(name);
        let added = space.make(mutation!(AddWhiteboardBlock, page = &space.page));
        Self {
            block: added.block.unwrap(),
            space,
        }
    }

    fn edit(&self, drawing: BridgeDrawingEdit) -> Result<BridgeApplied, String> {
        self.space.apply(mutation!(
            EditDrawing,
            page = &self.space.page,
            block = &self.block,
            drawing = drawing
        ))
    }

    fn add(&self, add: Vec<BridgeElement>) -> Result<Vec<String>, String> {
        let edit = BridgeDrawingEdit {
            add,
            ..Default::default()
        };
        self.edit(edit).map(|applied| applied.elements)
    }

    fn read(&self) -> BridgeDrawing {
        let asked = query!(Drawing, page = &self.space.page, block = &self.block);
        self.space.find(asked).drawing.unwrap()
    }
}

#[test]
fn a_whiteboard_s_elements_come_back_as_drawn_and_changed() {
    let board = Board::new("whiteboard");
    let ink = [1.5f32, 2.0, 0.25, 3.0, 4.0, 0.75];
    let picture = board.space.add_bytes(b"Lisbon at dusk".to_vec()).unwrap();
    let media = |size| BridgeMedia {
        name: "Dusk.png".into(),
        media_type: "image/png".into(),
        attachment: picture.clone(),
        size,
    };
    let mut drawn = vec![
        BridgeElement {
            pen: Pen::Brush,
            points: ink.iter().flat_map(|value| value.to_le_bytes()).collect(),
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
            color: "#123456".into(),
            width: 3,
            ..element(BridgeElementKind::Text)
        },
        BridgeElement {
            text: "Porto".into(),
            color: "purple".into(),
            ..element(BridgeElementKind::Note)
        },
        BridgeElement {
            media: Some(media(0)),
            ..element(BridgeElementKind::Image)
        },
    ];
    let ids = board.add(drawn.clone()).unwrap();
    for (element, id) in drawn.iter_mut().zip(&ids) {
        element.id = Some(id.clone());
    }
    drawn[5].media = Some(media(14));
    let read = board.read();
    assert_eq!(read.style, DrawingStyle::HandDrawn);
    assert_eq!(read.elements, drawn);

    let anchor = BridgeAnchor {
        element: ids[1].clone(),
        x: 1.0,
        y: 0.0,
    };
    let start = BridgeBinding {
        start: Some(anchor.clone()),
        end: Some(BridgeAnchor { x: 0.0, ..anchor }),
        ..Default::default()
    };
    let centred = BridgeBinding {
        centred_in: Some(ids[1].clone()),
        ..Default::default()
    };
    let change = |id: &str, text: Option<&str>, binding: &BridgeBinding| BridgeElementChange {
        doc_page: None,
        id: id.into(),
        x: 1.0,
        y: 2.0,
        w: 3.0,
        h: 4.0,
        rotation: 0.0,
        color: "data-3".into(),
        width: 2,
        text: text.map(Into::into),
        arrowhead: text.is_none().then_some(true),
        binding: binding.clone(),
    };
    let edit = BridgeDrawingEdit {
        change: vec![
            change(&ids[2], None, &start),
            change(&ids[3], Some("Porto"), &centred),
        ],
        remove: vec![ids[0].clone()],
        ..Default::default()
    };
    board.edit(edit).unwrap();
    let clean = DrawingStyle::Clean;
    board.space.make(mutation!(
        SetDrawingStyle,
        page = &board.space.page,
        block = &board.block,
        drawing_style = clean
    ));
    let read = board.read();
    assert_eq!((read.style, read.elements.len()), (clean, 5));
    let (arrow, text) = (&read.elements[1], &read.elements[2]);
    assert_eq!(arrow.binding, start);
    assert_eq!(
        (text.text.as_str(), text.color.as_str()),
        ("Porto", "data-3")
    );
    assert_eq!(text.binding, centred);
    let refused = board.add(vec![BridgeElement {
        shape: BridgeShape::Line,
        binding: centred,
        ..element(BridgeElementKind::Shape)
    }]);
    assert!(refused.is_err(), "an arrow is no text to centre in a shape");
}

#[test]
fn a_calculation_s_lines_come_back_computed_and_feed_a_chart() {
    let space = Space::new("calculation");
    let page = &space.page;
    let block = space.make(mutation!(AddCalculationBlock, page = page));
    let block = block.block.unwrap();
    let read = || {
        let asked = query!(Calculation, page = page, block = &block);
        space.find(asked).lines
    };
    let setup = |label: &str, formula: &str, style| LineSetup {
        label: label.into(),
        formula: formula.into(),
        style,
    };
    let plain = LineStyle::Plain;
    let on = |write| crate::api::workspace::BridgeMutation {
        page: Some(page.clone()),
        block: Some(block.clone()),
        ..write
    };
    let first = read()[0].id.clone();
    let flights = setup("Flights", "420", plain);
    space.make(on(mutation!(SetLine, line = &first, line_setup = flights)));
    let half = format!("{{{page}.{block}.{first}}} / 2");
    let total = setup("Per person", &half, LineStyle::Total);
    let total = space.make(on(mutation!(AddLine, after = &first, line_setup = total)));
    let total = total.line.unwrap();
    let note = setup("Note", "\"to pay\"", plain);
    space.make(on(mutation!(AddLine, after = &total, line_setup = note)));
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
            ("Flights", "420", BridgeValueKind::Number, plain),
            (
                "Per person",
                "210",
                BridgeValueKind::Number,
                LineStyle::Total
            ),
            ("Note", "to pay", BridgeValueKind::Text, plain),
        ]
    );
    assert_eq!(lines[1].formula, half);
    assert_eq!(lines[1].references, [Some("Flights".to_string())]);

    let chart = space.make(mutation!(AddChartBlock, page = page));
    let chart = chart.block.unwrap();
    let drawn = BridgeChartSetup {
        kind: ChartKind::Pie,
        table: None,
        page: Some(page.clone()),
        block: Some(block.clone()),
        source: None,
        group: None,
        value: BridgeChartValue::Count,
        field: None,
        filters: Vec::new(),
        unit: Some(BridgeGroupUnit::Month),
        from: None,
        to: None,
        over_time: false,
        even: false,
    };
    space.draw_chart(page, &chart, drawn.clone());
    let answer = space.find(query!(Chart, page = page, block = &chart));
    assert_eq!(answer.follows[0].kind, BridgeResourceKind::Block);
    assert_eq!(answer.follows[0].block.as_ref(), Some(&block));
    let answer = answer.chart.unwrap();
    assert_eq!(answer.setup, drawn);
    let point = &answer.points[0];
    assert_eq!((point.label.as_str(), point.value), ("Flights", 420.0));

    let broken = setup("Per person", "1 +", plain);
    let broken = space.apply(on(mutation!(SetLine, line = &total, line_setup = broken)));
    assert!(broken.unwrap_err().contains("character 4"));
    let bare = space.apply(on(mutation!(SetLine, line = &total)));
    assert!(bare.unwrap_err().contains("line_setup"));
    space.make(on(mutation!(RemoveLine, line = &first)));
    let left = &read()[0];
    assert_eq!(
        (left.value.as_str(), left.kind),
        ("#REF!", BridgeValueKind::Error)
    );
}

fn bytes(len: usize) -> Vec<u8> {
    (0..len).map(|at| (at % 253) as u8).collect()
}

#[test]
fn a_file_goes_in_from_its_path_shows_in_a_media_block_and_saves_out_unchanged() {
    let space = Space::new("media");
    let name = "Lisbon trip budget.pdf";
    let file = bytes(2 * liquid_core::PART + 12_345);
    let size = file.len() as i64;
    let mut events = Vec::new();
    let gather = |upload| {
        events.push(upload);
        true
    };
    space
        .add_file_with(space.file(name, &file), gather)
        .unwrap();
    assert!(
        events
            .iter()
            .any(|event| 0 < event.written && event.written < size)
    );
    assert!(events.is_sorted_by_key(|event| event.written));
    let last = events.last().unwrap();
    assert_eq!((last.written, last.size), (size, size));
    let attachment = last.attachment.clone().expect("the last event names it");
    let block = space.make(mutation!(
        AddMediaBlock,
        page = &space.page,
        text = name,
        media_type = "application/pdf",
        attachment = &attachment
    ));
    let block = block.block.unwrap();
    let media = space
        .find(query!(Media, page = &space.page, block = &block))
        .media;
    let shown = BridgeMedia {
        name: name.into(),
        media_type: "application/pdf".into(),
        attachment: attachment.clone(),
        size,
    };
    assert_eq!(media, Some(shown));

    let neighbor = space.file(".saved.pdf.liquid-saving", "not Liquid's");
    let dir = space.folder.0.join("files");
    for name in ["saved.pdf".to_owned(), format!("{}.pdf", "b".repeat(251))] {
        let saved = dir.join(name);
        let path = saved.to_string_lossy().into_owned();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&saved, b"prior").unwrap();
            std::fs::set_permissions(&saved, std::fs::Permissions::from_mode(0o444)).unwrap();
            if std::fs::File::options().write(true).open(&saved).is_err() {
                assert!(
                    space
                        .save_attachment(attachment.clone(), path.clone())
                        .is_err()
                );
                assert_eq!(std::fs::read(&saved).unwrap(), b"prior");
            }
            std::fs::set_permissions(&saved, std::fs::Permissions::from_mode(0o640)).unwrap();
        }
        space.save_attachment(attachment.clone(), path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                saved.metadata().unwrap().permissions().mode() & 0o777,
                0o640
            );
        }
        assert_eq!(std::fs::read(&saved).unwrap(), file);
    }
    assert_eq!(std::fs::read(neighbor).unwrap(), b"not Liquid's");
    let left = std::fs::read_dir(&dir).unwrap().count();
    assert_eq!(left, 4, "no partial copy stays beside it");
}

#[test]
fn a_range_reads_its_bytes_across_parts_and_is_refused_outside_the_file() {
    let space = Space::new("media-range");
    let part = liquid_core::PART;
    let file = bytes(2 * part + 12_345);
    let size = file.len();
    let attachment = space.add_bytes(file.clone()).unwrap();
    let read = |start: i64, length| space.read_attachment_range(attachment.clone(), start, length);
    for (start, length) in [
        (3, 20),
        (part - 10, 20),
        (size - 5, 5),
        (size, 0),
        (0, part),
    ] {
        let range = read(start as i64, length as i64).unwrap();
        assert_eq!(range, file[start..start + length]);
    }
    for (start, length, why) in [
        (size as i64 - 4, 5, "past the end"),
        (-1, 5, "before the start"),
        (0, -1, "negative length"),
        (0, part as i64 + 1, "longer than a part"),
    ] {
        assert!(read(start, length).is_err(), "{why}");
    }
    let unknown = space.read_attachment_range("0".repeat(64), 0, 1);
    assert!(unknown.is_err());
    assert_eq!(space.read_attachment(attachment).unwrap(), file);
}

#[test]
fn a_chat_block_comes_back_with_its_thread_its_newest_title_and_its_height() {
    let space = Space::new("conversation");
    let page = &space.page;
    let block = space
        .make(mutation!(AddConversationBlock, page = page))
        .block;
    let block = block.unwrap();
    let read = || {
        space
            .find(query!(Conversation, page = page, block = &block))
            .conversation
    };
    assert_eq!(read(), Some(Conversation::default()));

    let chosen = ConversationThread {
        address: Some("studio.example:4000".into()),
        environment: "env-studio".into(),
        thread: "thread-1".into(),
        title: "New thread".into(),
    };
    let on = |write| crate::api::workspace::BridgeMutation {
        page: Some(page.clone()),
        block: Some(block.clone()),
        ..write
    };
    space.make(on(mutation!(
        SetConversation,
        conversation = chosen.clone()
    )));
    space.make(on(mutation!(
        FollowConversationTitle,
        text = "Fix the login"
    )));
    space.make(on(mutation!(SetConversationHeight, height = 480)));
    let shown = Conversation {
        thread: Some(ConversationThread {
            title: "Fix the login".into(),
            ..chosen
        }),
        height: Some(480),
    };
    assert_eq!(read(), Some(shown));

    let huge = on(mutation!(SetConversationHeight, height = 70_000));
    assert!(space.apply(huge).unwrap_err().contains("height"));
}
