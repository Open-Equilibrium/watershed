use liquid_core::{
    AreaId, BlockKind, Created, Found, LeftOut, MarkdownFile, MarkdownItem, MarkdownLine, Mutation,
    PageId, SectionEdit, TextMark, TextStyle, chat_blocks, chat_task_markers,
};

use super::kinds;
use crate::common::*;

fn import(workspace: &mut Workspace, area: &AreaId, files: &[(&str, &str)]) -> PageId {
    let files = files
        .iter()
        .map(|(path, text)| MarkdownFile {
            path: (*path).into(),
            text: (*text).into(),
        })
        .collect();
    let import = Mutation::ImportMarkdown {
        area: area.clone(),
        parent: None,
        files,
        images: Vec::new(),
    };
    let Created::Page(page) = created(workspace, import) else {
        panic!("a Page")
    };
    page
}

fn lines(items: Vec<MarkdownItem>) -> Vec<MarkdownLine> {
    items
        .into_iter()
        .map(|item| match item {
            MarkdownItem::Line(line) => line,
            other => panic!("a line, not {other:?}"),
        })
        .collect()
}

#[test]
fn imported_pages_follow_the_ones_under_the_same_parent_in_the_order_of_their_paths() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    let trips = page(&mut workspace, &home, "Trips");
    let old = Mutation::CreatePage {
        table: None,
        id: None,
        area: home.clone(),
        parent: Some(trips.clone()),
        title: "Old".into(),
    };
    apply(&mut workspace, old).unwrap();
    page(&mut workspace, &home, "Work");
    let paths = [
        "b/2.md",
        "b/1.md",
        "b/1/deep.md",
        "a.md",
        "c/only.md",
        "b.md",
    ];
    let files: Vec<MarkdownFile> = paths
        .iter()
        .map(|path| MarkdownFile {
            path: (*path).into(),
            text: "text".into(),
        })
        .collect();
    for parent in [Some(trips), None] {
        let import = Mutation::ImportMarkdown {
            area: home.clone(),
            parent,
            files: files.clone(),
            images: Vec::new(),
        };
        apply(&mut workspace, import).unwrap();
    }
    page(&mut workspace, &home, "Last");
    let titles: Vec<String> = workspace
        .pages(&home)
        .unwrap()
        .into_iter()
        .map(|page| page.title)
        .collect();
    let imported = ["a", "b", "1", "deep", "2", "c", "only"];
    let expected = [
        &["Trips", "Old"][..],
        &imported,
        &["Work"],
        &imported,
        &["Last"],
    ]
    .concat();
    assert_eq!(titles, expected);
}

#[test]
fn an_exported_page_imports_again_as_the_same_page() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    for text in [
        "# Trip to Lisbon\n\n## Plan\n\nFive **days**, *one* in ~~Faro~~ `Porto`: see [the guide](https://example.com), 2 * 3 = 6 and a_b.\n\n- Pack\n- [ ] Book the flat\n- [x] Renew the passport\n\n1. Fly\n2. Land\n\n> Tram 28 is crowded\n>\n> before ten\n\n---\n\n1999\\. was a year\n\n```rust\nlet x = 1;\n```\n\n$$\nx^2\n$$\n\n| City | Days |\n| --- | --- |\n| Lisbon | 5 |\n",
        "# Trip\n\n- Pack\n  - Shirts\n    - Socks\n- Book\n\n1. Fly\n   - Seat\n     1. Window\n",
        "# Trip\n\n1. Fly\n   - Seat\n2. Land\n",
    ] {
        let page = import(&mut workspace, &home, &[("Trip.md", text)]);
        let export = workspace.export_markdown(&page, false).unwrap();
        assert_eq!(export.files[0].text, text);
        assert!(export.left_out.is_empty());
        if text.contains("Lisbon") {
            let found = workspace.search("lisbon", Found::Row, 10).unwrap();
            assert_eq!(found.len(), 1);
        }
        let again = import(&mut workspace, &home, &[("Again.md", text)]);
        assert_eq!(kinds(&mut workspace, &again), kinds(&mut workspace, &page));
    }
}

#[test]
fn subpages_export_as_a_folder_whose_links_lead_to_their_files() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    let habits = import(&mut workspace, &home, &[("Habits.md", "Daily.")]);
    let links =
        format!("See [day one](Trip/Day%20one.md) and [the tracker](liquid://page/{habits}/b1).");
    let trip = import(
        &mut workspace,
        &home,
        &[
            ("Trip.md", &links),
            ("Trip/Day one.md", "Back to [the trip](../Trip.md)."),
            ("Trip/day one.markdown", "Again"),
        ],
    );
    let board = Mutation::AddWhiteboardBlock {
        id: None,
        page: trip.clone(),
        after: None,
    };
    block(&mut workspace, board);
    let alone = workspace.export_markdown(&trip, false).unwrap();
    let left_out = LeftOut {
        kind: BlockKind::Whiteboard,
        name: String::new(),
    };
    assert_eq!((alone.files.len(), alone.left_out), (1, vec![left_out]));
    let files: Vec<_> = workspace
        .export_markdown(&trip, true)
        .unwrap()
        .files
        .into_iter()
        .map(|file| (file.path, file.text))
        .collect();
    assert_eq!(
        files,
        [
            (
                "Trip.md".into(),
                "# Trip\n\nSee [day one](Trip/Day%20one.md) and [the tracker](Habits.md).\n".into()
            ),
            (
                "Trip/Day one.md".into(),
                "# Day one\n\nBack to [the trip](../Trip.md).\n".into()
            ),
            ("Trip/day one 2.md".into(), "# day one\n\nAgain\n".into()),
        ]
    );
}

#[test]
fn copied_text_pastes_back_with_its_styles_and_text_from_elsewhere_keeps_its_escapes() {
    let copied = vec![
        MarkdownLine {
            style: TextStyle::Heading(2),
            indent: 0,
            runs: vec![("Plan".into(), vec![])],
        },
        MarkdownLine {
            style: TextStyle::Todo { done: false },
            indent: 0,
            runs: vec![
                ("Book ".into(), vec![]),
                ("the flat".into(), vec![TextMark::Bold]),
            ],
        },
    ];
    let text = liquid_core::markdown_of(&copied);
    assert_eq!(text, "## Plan\n\n- [ ] Book **the flat**\n");
    assert_eq!(lines(liquid_core::pasted_markdown(&text, true)), copied);
    let pasted = |text: &str, ours: bool| -> Vec<String> {
        lines(liquid_core::pasted_markdown(text, ours))
            .iter()
            .map(MarkdownLine::text)
            .collect()
    };
    assert_eq!(
        pasted("One\nTwo\n\n| a | b |\n| - | - |\n| 1 | 2 |", false),
        ["One", "Two", "| a | b |", "| --- | --- |", "| 1 | 2 |"]
    );
    assert_eq!(
        pasted("regex \\d+ and a\\_b, AT&amp;T\n\n    indented", false),
        ["regex \\d+ and a\\_b, AT&amp;T", "    indented"]
    );
    assert_eq!(pasted("a\\_b and **c**", true), ["a_b and c"]);
    let parsed = |text: &str| -> Vec<(TextStyle, String)> {
        lines(liquid_core::parse_markdown(text))
            .into_iter()
            .map(|line| (line.style, line.text()))
            .collect()
    };
    assert_eq!(
        parsed("> <div>x</div>\n\nAfter"),
        [
            (TextStyle::Quote, "<div>x</div>".into()),
            (TextStyle::Paragraph, "After".into())
        ]
    );
    assert_eq!(
        parsed("---\r\ntitle: x\r\n---\r\n\r\nBody"),
        [
            (TextStyle::Paragraph, "---\ntitle: x\n---".into()),
            (TextStyle::Paragraph, "Body".into())
        ]
    );
}

#[test]
fn chat_task_markers_are_the_parsers_own_as_utf16_offsets_into_the_source() {
    let text = "---\r\ntitle: Ä\r\n---\r\n🙂\r\n\r\n    - [ ] code\r\n\r\n<!--\r\n- [ ] hidden\r\n-->\r\n\r\n- [ ] one\r\n- [X] two\r\n";
    let source: Vec<u16> = text.encode_utf16().collect();
    let markers: Vec<String> = chat_task_markers(text)
        .into_iter()
        .map(|at| String::from_utf16(&source[at..at + 9]).unwrap())
        .collect();
    assert_eq!(markers, ["[ ] one\r\n", "[X] two\r\n"]);
}

#[test]
fn a_chat_list_item_has_one_marker_whatever_it_holds() {
    let shown = |text: &str| -> Vec<(TextStyle, u8, String)> {
        chat_blocks(text)
            .into_iter()
            .map(|item| match item {
                MarkdownItem::Line(line) => (line.style, line.indent, line.text()),
                MarkdownItem::Image { path, .. } => (TextStyle::Paragraph, 9, path),
                MarkdownItem::Math(math) => (TextStyle::Paragraph, 9, math),
                _ => panic!("a line, a picture or math"),
            })
            .collect()
    };
    let todo = |done| TextStyle::Todo { done };
    let rest = TextStyle::Paragraph;
    for (text, blocks) in [
        (
            "- [ ] Before ![](a.png) after\n- [x] ![](b.png)\n- [ ] c",
            vec![
                (todo(false), 0, "Before "),
                (rest, 9, "a.png"),
                (rest, 1, " after"),
                (todo(true), 0, ""),
                (rest, 9, "b.png"),
                (todo(false), 0, "c"),
            ],
        ),
        (
            "- [ ] one\n  wrapped\n\n  <b>\n- [x] $$x$$",
            vec![
                (todo(false), 0, "one"),
                (rest, 1, "wrapped"),
                (rest, 1, "<b>"),
                (todo(true), 0, ""),
                (rest, 9, "x"),
            ],
        ),
        (
            "1. a ![](a.png) b\n2. c\n   - d\n     e",
            vec![
                (TextStyle::Numbered, 0, "a "),
                (rest, 9, "a.png"),
                (rest, 1, " b"),
                (TextStyle::Numbered, 0, "c"),
                (TextStyle::Bullet, 1, "d"),
                (rest, 2, "e"),
            ],
        ),
    ] {
        let expected: Vec<_> = blocks
            .into_iter()
            .map(|(style, indent, text)| (style, indent, text.to_owned()))
            .collect();
        assert_eq!(shown(text), expected, "{text}");
        let boxes = expected
            .iter()
            .filter(|(style, ..)| matches!(style, TextStyle::Todo { .. }))
            .count();
        assert_eq!(chat_task_markers(text).len(), boxes, "{text}");
    }
}

#[test]
fn a_code_block_says_whether_its_fence_closed() {
    for (text, expected) in [
        ("```mermaid\nA\n```", true),
        ("```mermaid\nA\n```\n\nafter", true),
        ("~~~~mermaid\n~~~\n~~~~", true),
        ("> ```mermaid\n> A\n> ```", true),
        ("```mermaid\n```", true),
        ("    indented", true),
        ("```mermaid", false),
        ("```mermaid\nA", false),
        ("```mermaid\nA\n``", false),
        ("````mermaid\nA\n```", false),
        ("```mermaid\nA\n~~~", false),
        ("```mermaid\nA\n> ```", false),
        ("> ```mermaid\n> A\n\nafter", false),
        ("- ```mermaid\n  A\n\nafter", false),
    ] {
        let found = chat_blocks(text).into_iter().find_map(|item| match item {
            MarkdownItem::Code { closed, .. } => Some(closed),
            _ => None,
        });
        assert_eq!(found, Some(expected), "{text}");
    }
}

#[test]
fn a_picture_inside_a_chat_link_keeps_where_the_link_goes() {
    let linked = |text: &str, to: &str| {
        let runs = vec![(text.to_owned(), vec![TextMark::Link(to.to_owned())])];
        MarkdownItem::Line(MarkdownLine {
            style: TextStyle::Paragraph,
            indent: 0,
            runs,
        })
    };
    let shot = MarkdownItem::Image {
        path: "shot.png".to_owned(),
        alt: "Shot".to_owned(),
    };
    assert_eq!(
        chat_blocks(
            "[![Shot](shot.png)](https://a.example)\n\n[![](https://b.example/i.svg)](https://b.example)"
        ),
        [
            shot,
            linked("Shot", "https://a.example"),
            linked("https://b.example", "https://b.example"),
        ]
    );
}

#[test]
fn markdown_pastes_at_a_paragraph_start_between_its_sections_halves_and_nowhere_else() {
    let (mut workspace, _, page) = private_page("Trip");
    let (block, view) = section(&mut workspace, &page, None, "Plan: rest");
    let split = SectionEdit::Split {
        at: 6,
        style: TextStyle::Paragraph,
    };
    apply(
        &mut workspace,
        Mutation::EditSection {
            page: page.clone(),
            block,
            edits: vec![split],
        },
    )
    .unwrap();
    let Created::Block { view: tail, .. } = created(
        &mut workspace,
        Mutation::PasteMarkdown {
            page: page.clone(),
            view: view.clone(),
            at: 6,
            text: "Fly\n\n- Pack\n".into(),
            id: None,
        },
    ) else {
        panic!("the second half")
    };
    let shown = workspace.views(&page, 0, usize::MAX).unwrap();
    assert_eq!(shown.last().map(|last| &last.id), Some(&tail));
    let text: Vec<String> = super::texts(&mut workspace, &page)
        .concat()
        .iter()
        .map(|line| line.trim().to_owned())
        .collect();
    assert_eq!(text, ["Plan:", "Fly", "Pack", "rest"]);
    let before = (
        super::texts(&mut workspace, &page),
        super::entries(&mut workspace).len(),
    );
    let inside = Mutation::PasteMarkdown {
        page: page.clone(),
        view: view.clone(),
        at: 3,
        text: "Lost?".into(),
        id: None,
    };
    assert_eq!(
        apply(&mut workspace, inside),
        Err(liquid_core::Error::OutOfRange)
    );
    let after = (
        super::texts(&mut workspace, &page),
        super::entries(&mut workspace).len(),
    );
    assert_eq!(after, before);
}
