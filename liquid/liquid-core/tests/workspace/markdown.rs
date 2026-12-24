use liquid_core::{
    AreaId, BlockId, BlockKind, Created, Document, Found, LeftOut, MarkdownFile, MarkdownItem,
    MarkdownLine, MemoryStore, Mutation, PageId, Paragraph, SectionEdit, Store, TextMark,
    TextStyle, ViewId, Write, chat_blocks, chat_task_markers,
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
fn a_paragraph_with_line_breaks_reads_back_as_one_paragraph() {
    for style in [TextStyle::Paragraph, TextStyle::Bullet, TextStyle::Quote] {
        let kept = vec![MarkdownLine {
            style,
            indent: 0,
            runs: vec![
                ("Note\n\n- one\n2. two\n# three\n".into(), vec![]),
                ("+ 4".into(), vec![TextMark::Bold]),
                ("\n".into(), vec![]),
                ("3) four".into(), vec![TextMark::Bold]),
            ],
        }];
        let text = liquid_core::markdown_of(&kept);
        assert_eq!(lines(liquid_core::parse_markdown(&text)), kept, "{text}");
    }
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

fn page_with_caret(w: &mut Workspace, page: &PageId, caret: &Created) -> Vec<String> {
    let Created::Caret { view: held, at, .. } = caret else {
        panic!("a caret, not {caret:?}")
    };
    let views = w.views(page, 0, usize::MAX).unwrap();
    views
        .iter()
        .map(|view| {
            let code = view.kind == BlockKind::Code;
            let mut text = if code {
                w.code(page, &view.block).unwrap().unwrap().text
            } else {
                let lines = w.section(page, &view.block).unwrap().unwrap();
                let lines: Vec<String> = lines.iter().map(Paragraph::text).collect();
                lines.join("/")
            };
            if &view.id == held {
                text.insert(*at, '|');
            }
            if code { format!("<{text}>") } else { text }
        })
        .collect()
}

#[test]
fn pasted_markdown_joins_the_section_around_it_and_ends_at_a_caret() {
    let around = "Intro\n```sh\nls\n```\nOutro";
    let cases: [(&str, &str, &[&str]); 12] = [
        (
            "Pl|an\nIdeas",
            around,
            &["Pl/Intro", "<ls>", "Outro|/an/Ideas"],
        ),
        (
            "Plan|\nIdeas",
            around,
            &["Plan/Intro", "<ls>", "Outro|/Ideas"],
        ),
        ("|Plan", around, &["Intro", "<ls>", "Outro|/Plan"]),
        ("|", around, &["Intro", "<ls>", "Outro|"]),
        (
            "Days\n|\nMore",
            around,
            &["Days/Intro", "<ls>", "Outro|/More"],
        ),
        ("|\nMore", around, &["Intro", "<ls>", "Outro|/More"]),
        ("Pl|ot\nmo|an", around, &["Pl/Intro", "<ls>", "Outro|/an"]),
        ("Pl|an", "Intro\n```\nls\n```", &["Pl/Intro", "<ls|>", "an"]),
        ("|Plan", "```\nls\n```\nOutro", &["<ls>", "Outro|/Plan"]),
        ("|", "```\na\n```\n```\nb\n```", &["<a>", "<b|>"]),
        ("Pl|an", "a\n\n---\n\n- b", &["Pl/a/b|/an"]),
        (
            "Pl|an",
            "a\n```\nx\n```\nb\n```\ny\n```\nc",
            &["Pl/a", "<x>", "b", "<y>", "c|/an"],
        ),
    ];
    for (before, text, after) in cases {
        let (mut workspace, _, page) = private_page("Trip");
        let mut parts = before.split('|');
        let at = parts.next().unwrap().len() + 1;
        let rest = parts.next().unwrap();
        let delete = parts.next().map_or(0, |_| rest.len());
        let plain = before.replace('|', "");
        let (_, view) = section(&mut workspace, &page, None, &plain);
        let paste = Mutation::PasteMarkdown {
            page: page.clone(),
            view,
            at,
            delete,
            text: text.into(),
        };
        let caret = created(&mut workspace, paste);
        let shown = page_with_caret(&mut workspace, &page, &caret);
        assert_eq!(shown, after, "{text:?} in {before:?}");
        workspace.undo(&owner()).unwrap().unwrap();
        let lines = super::texts(&mut workspace, &page);
        assert_eq!(lines, [plain.split('\n').collect::<Vec<_>>()], "{before:?}");
    }
}

#[test]
fn pasted_markdown_keeps_its_own_look_and_the_section_the_block_people_link_to() {
    let (mut workspace, _, page) = private_page("Trip");
    let (block, view) = section(&mut workspace, &page, None, "Plan");
    let bold = Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![
            SectionEdit::Mark {
                start: 1,
                end: 5,
                mark: TextMark::Bold,
            },
            SectionEdit::Style {
                at: 0,
                style: TextStyle::Bullet,
            },
        ],
    };
    apply(&mut workspace, bold).unwrap();
    let paste = |at, text: &str| Mutation::PasteMarkdown {
        page: page.clone(),
        view: view.clone(),
        at,
        delete: 0,
        text: text.into(),
    };
    apply(&mut workspace, paste(3, "# Fly\n*now*")).unwrap();
    let shown: Vec<_> = workspace
        .section(&page, &block)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|line| {
            (
                line.style,
                line.runs[0].text.clone(),
                line.runs[0].marks.clone(),
            )
        })
        .collect();
    let expected = [
        (TextStyle::Bullet, "Pl".to_owned(), vec![TextMark::Bold]),
        (TextStyle::Heading(1), "Fly".to_owned(), vec![]),
        (
            TextStyle::Paragraph,
            "now".to_owned(),
            vec![TextMark::Italic],
        ),
        (TextStyle::Bullet, "an".to_owned(), vec![TextMark::Bold]),
    ];
    assert_eq!(shown, expected);
    apply(&mut workspace, paste(1, "```\nls\n```")).unwrap();
    let views = workspace.views(&page, 0, usize::MAX).unwrap();
    let blocks: Vec<_> = views.iter().map(|view| (&view.kind, &view.block)).collect();
    assert_eq!(blocks[0].0, &BlockKind::Code);
    assert_eq!(blocks[1..], [(&BlockKind::Section, &block)]);
    let outside = apply(&mut workspace, paste(99, "Lost?"));
    assert_eq!(outside, Err(liquid_core::Error::OutOfRange));
    assert_eq!(workspace.views(&page, 0, usize::MAX).unwrap(), views);
}

#[test]
fn markdown_pasted_over_marked_text_keeps_no_mark_of_it() {
    let (mut workspace, _, page) = private_page("Trip");
    for (text, starts) in [("Plan now", 1), ("Plan now", 3), ("Plan now then", 7)] {
        let (block, view) = section(&mut workspace, &page, None, text);
        let end = text.len() + 1;
        let mark = |start, end, mark| SectionEdit::Mark { start, end, mark };
        let marks = Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![
                mark(1, end, TextMark::Bold),
                mark(1, end, TextMark::Strike),
                mark(2, 4, TextMark::Code),
                mark(6, 9, TextMark::Link("https://a.example".into())),
            ],
        };
        apply(&mut workspace, marks).unwrap();
        for (delete, pasted) in [
            (0, "New"),
            (end - starts, "Intro\n```\nls\n```\nOutro"),
            (0, "- Last"),
        ] {
            let paste = Mutation::PasteMarkdown {
                page: page.clone(),
                view: view.clone(),
                at: starts,
                delete: delete.min(end - starts),
                text: pasted.into(),
            };
            apply(&mut workspace, paste).unwrap();
            let views = workspace.views(&page, 0, usize::MAX).unwrap();
            let sections = views.iter().filter(|view| view.kind == BlockKind::Section);
            let runs: Vec<_> = sections
                .flat_map(|view| workspace.section(&page, &view.block).unwrap().unwrap())
                .flat_map(|line| line.runs)
                .filter(|run| ["New", "Intro", "Outro", "Last"].contains(&run.text.as_str()))
                .collect();
            assert!(!runs.is_empty());
            for run in runs {
                assert_eq!(run.marks, [], "{} at {starts} of {text}", run.text);
            }
            workspace.undo(&owner()).unwrap().unwrap();
        }
    }
}

struct Pasted {
    at: usize,
    delete: usize,
    lines: Vec<String>,
}

fn pasted_on(store: &MemoryStore, page: &PageId, view: &ViewId, pasted: &Pasted) -> MemoryStore {
    let mut workspace = Workspace::open(store.clone()).unwrap();
    let paste = Mutation::PasteMarkdown {
        page: page.clone(),
        view: view.clone(),
        at: pasted.at,
        delete: pasted.delete,
        text: pasted.lines.join("\n\n"),
    };
    apply(&mut workspace, paste).unwrap();
    workspace.into_store()
}

fn merged([into, from]: [&MemoryStore; 2], page: &PageId, block: &BlockId) -> Vec<String> {
    let document = Document::Page(page.clone());
    let writes: Vec<Write> = from
        .clone()
        .chunks(&document)
        .unwrap()
        .into_iter()
        .map(|chunk| Write::Append {
            document: document.clone(),
            chunk,
        })
        .collect();
    let mut store = into.clone();
    store.migrate(&writes).unwrap();
    let mut both = Workspace::open(store).unwrap();
    assert_eq!(texts(&mut both, page).len(), 1);
    paragraphs(&mut both, page, block).unwrap()
}

#[test]
fn lines_two_devices_paste_at_once_both_stay_and_double_no_text_there_was() {
    let text = "abcd\n\nefgh\nijkl";
    let mut dice = 7_u64;
    let mut below = |sides: usize| {
        dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (dice >> 33) as usize % sides
    };
    for round in 0..120 {
        let (mut workspace, _, page) = private_page("Trip");
        let (block, view) = section(&mut workspace, &page, None, text);
        let store = workspace.into_store();
        let mut paste = |device: &str| {
            let at = 1 + below(text.len() + 1);
            let most = (text.len() + 2 - at).min(4);
            Pasted {
                at,
                delete: below(2) * below(most),
                lines: (0..=below(3))
                    .map(|line| format!("{device}{line}"))
                    .collect(),
            }
        };
        let mut both = [paste("X"), paste("Y")];
        if round % 3 == 0 {
            both[1].at = both[0].at;
            both[1].delete = 0;
        }
        let [desk, laptop] = &both;
        let [here, there] = [desk, laptop].map(|pasted| pasted_on(&store, &page, &view, pasted));
        let shown = merged([&here, &there], &page, &block);
        assert_eq!(shown, merged([&there, &here], &page, &block));
        let cut = |unit: usize| {
            let gone = |pasted: &Pasted| (pasted.at..pasted.at + pasted.delete).contains(&unit);
            both.iter().any(gone)
        };
        let left: String = text
            .char_indices()
            .filter(|(at, unit)| *unit != '\n' && !cut(at + 1))
            .map(|(_, unit)| unit)
            .collect();
        let all = shown.concat();
        let kept: String = all.chars().filter(char::is_ascii_lowercase).collect();
        let place = format!("{shown:?} from {} and {}", desk.at, laptop.at);
        assert_eq!(kept, left, "{place}");
        for line in desk.lines.iter().chain(&laptop.lines) {
            assert_eq!(
                shown.iter().filter(|text| text.contains(line)).count(),
                1,
                "{place}"
            );
        }
    }
}
