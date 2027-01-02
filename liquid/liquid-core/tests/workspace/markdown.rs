use liquid_core::{
    AreaId, BlockId, BlockKind, Changed, Document, Found, LeftOut, MarkdownFile, MarkdownItem,
    MarkdownLine, MemoryStore, Mutation, PageId, SectionEdit, Store, TextMark, TextStyle, ViewId,
    Write, chat_task_markers,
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
        roots: Vec::new(),
        area: area.clone(),
        parent: None,
        files,
        images: Vec::new(),
    };
    id_of!(Page, created(workspace, import))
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
    apply(&mut workspace, new_page(&home, Some(&trips), "Old")).unwrap();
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
            roots: Vec::new(),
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
fn a_large_table_round_trips_through_a_page_but_shows_as_source_in_chat() {
    let (mut w, area, _) = private_page("Trip");
    let mut text = format!("{}\n{}\n", "|h".repeat(10), "|-".repeat(10));
    for n in 1..=500 {
        text.push_str(&format!("|row {n}\n"));
    }
    let page = import(&mut w, &area, &[("Plan.md", &text)]);
    assert_eq!(kinds(&mut w, &page), [BlockKind::Database]);
    let rows = exported_table(&mut w, &page);
    assert_eq!(rows.len(), 501);
    for (n, row) in rows.iter().enumerate().skip(1) {
        assert_eq!(row.len(), 10);
        assert_eq!(row[0], format!("row {n}"));
    }
    let chat = liquid_core::chat_blocks(&text);
    assert!(matches!(&chat[..], [MarkdownItem::Line(line)] if line.text() == text.trim_end()));
}

#[test]
fn a_table_over_the_import_limits_keeps_its_source() {
    let (mut w, area, _) = private_page("Trip");
    for (width, limit) in [
        (2, liquid_core::MAX_IMPORTED_ROWS),
        (32, liquid_core::MAX_IMPORTED_CELLS / 32),
    ] {
        let header = format!("{}\n{}\n", "|h".repeat(width), "|-".repeat(width));
        let text = header + &"|x\n".repeat(limit + 1);
        let page = import(&mut w, &area, &[("Plan.md", &text)]);
        assert_eq!(texts(&mut w, &page).concat().join("\n"), text.trim_end());
        delete_page(&mut w, &page);
    }
}

#[test]
fn an_imported_table_announces_each_change_to_it() {
    let mut workspace = workspace();
    let import = Mutation::ImportMarkdown {
        roots: Vec::new(),
        area: area(&mut workspace, "Private"),
        parent: None,
        files: vec![MarkdownFile {
            path: "Trip.md".into(),
            text: "| City | Days |\n| --- | --- |\n| Lisbon |  |\n| Porto | 2 |\n".into(),
        }],
        images: Vec::new(),
    };
    let changed = apply(&mut workspace, import).unwrap().changed;
    let tables = changed.iter().filter(|at| matches!(at, Changed::Table(_)));
    assert_eq!(tables.count(), 8);
}

#[test]
fn an_exported_page_imports_again_as_the_same_page() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    for text in [
        "# Trip to Lisbon\n\n## Plan\n\nFive **days**, *one* in ~~Faro~~ `Porto`: see [the guide](https://example.com), 2 * 3 = 6 and a_b.\n\n- Pack\n- [ ] Book the flat\n- [x] Renew the passport\n\n1. Fly\n2. Land\n\n> Tram 28 is crowded\n>\n> before ten\n\n---\n\n1999\\. was a year\n\n```rust\nlet x = 1;\n```\n\n$$\nx^2\n$$\n\n| City | Days |\n| --- | --- |\n| Lisbon | 5 |\n",
        "# Trip\n\n- Pack\n  - Shirts\n    - Socks\n- Book\n\n1. Fly\n   - Seat\n     1. Window\n",
        "# Trip\n\n1. Fly\n   - Seat\n2. Land\n",
        "# Prices\n\n> [!NOTE]\n> **Who keeps the old price?**\n>\n> - Yearly contracts\n>   - Schools\n>\n> ## Later\n>\n> > Slow\n> >\n> > is smooth\n>\n> - [ ] Ask \\[!TIP\\]\n\n> [!TIP]\n> One\\\n> line\n\n> [!TIP]\n> 1. Next\n\n> Said\n\n> [!IMPORTANT]\n> a\n\n> [!WARNING]\n> b\n\n> [!CAUTION]\n> c\n\nEnd\n",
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
            callout: None,
            runs: vec![("Plan".into(), vec![])],
        },
        MarkdownLine {
            style: TextStyle::Todo { done: false },
            indent: 0,
            callout: None,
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
            callout: None,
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
fn a_picture_inside_a_chat_link_keeps_where_the_link_goes() {
    let linked = |text: &str, to: &str| {
        let runs = vec![(text.to_owned(), vec![TextMark::Link(to.to_owned())])];
        MarkdownItem::Line(MarkdownLine {
            style: TextStyle::Paragraph,
            indent: 0,
            callout: None,
            runs,
        })
    };
    let shot = MarkdownItem::Image {
        path: "shot.png".to_owned(),
        alt: "Shot".to_owned(),
    };
    assert_eq!(
        liquid_core::chat_blocks(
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
fn mixed_markdown_inherits_the_callout_around_the_caret() {
    let (mut w, area, _) = private_page("Trip");
    let page = import(&mut w, &area, &[("Plan.md", "> [!TIP]\n> Plan")]);
    let view = w.views(&page, 0, 1).unwrap().remove(0);
    let home = w
        .section(&page, &view.block)
        .unwrap()
        .unwrap()
        .remove(0)
        .callout
        .unwrap();
    let paste = Mutation::PasteMarkdown {
        ours: false,
        page: page.clone(),
        view: view.id,
        at: 3,
        delete: 0,
        text: "Intro\n\n| Header |\n| --- |\n| Cell |\n\n```\ncode\n```\nOutro\n\n> [!NOTE]\n> Own"
            .into(),
    };
    apply(&mut w, paste).unwrap();
    let sections = w.views(&page, 0, 3).unwrap();
    let mut read = |i: usize| w.section(&page, &sections[i].block).unwrap().unwrap();
    let (top, bottom) = (read(0), read(2));
    assert_eq!(top.len(), 5);
    assert!(top.iter().all(|p| p.callout.as_ref() == Some(&home)));
    assert_eq!(bottom[0].callout.as_ref(), Some(&home));
    assert_eq!(
        bottom[1].callout.as_ref().unwrap().kind,
        liquid_core::CalloutKind::Note
    );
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
        ours: false,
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
            block,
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
                ours: false,
                page: page.clone(),
                view: view.clone(),
                at: starts,
                delete,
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
        ours: false,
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

#[test]
fn pasted_markdown_with_code_splits_the_section_it_lands_in() {
    let around = "Intro\n```\nls\n```\nOutro";
    let cases: [(&str, &str, &[&[&str]]); 4] = [
        (
            "Pl|an\nIdeas",
            around,
            &[&["Pl", "Intro"], &["Code"], &["Outro", "an", "Ideas"]],
        ),
        (
            "Pl|an",
            "Intro\n```\nls\n```",
            &[&["Pl", "Intro"], &["Code"], &["an"]],
        ),
        (
            "Days\n|\nMore",
            "```\nls\n```\nOutro",
            &[&["Days"], &["Code"], &["Outro", "More"]],
        ),
        (
            "Pl|an",
            "a\n```\nx\n```\nb\n```\ny\n```\nc",
            &[&["Pl", "a"], &["Code"], &["b"], &["Code"], &["c", "an"]],
        ),
    ];
    for (before, text, after) in cases {
        let (mut workspace, _, page) = private_page("Trip");
        let at = before.find('|').unwrap() + 1;
        let (_, view) = section(&mut workspace, &page, None, &before.replace('|', ""));
        let paste = Mutation::PasteMarkdown {
            ours: false,
            page: page.clone(),
            view,
            at,
            delete: 0,
            text: text.into(),
        };
        apply(&mut workspace, paste).unwrap();
        assert_eq!(
            texts(&mut workspace, &page),
            after,
            "{text:?} in {before:?}"
        );
    }
}

#[test]
fn reserved_names_keep_their_links_on_export_and_reimport() {
    let mut w = workspace();
    let home = area(&mut w, "Private");
    let source = [
        (
            "Trip.md",
            "[plan](Trip/b.md) [other](Trip/a%3Fb%3Ac.md#here)",
        ),
        ("Trip/Plan.md", ""),
        ("Trip/b.md", "# Plan#2 %20"),
        ("Trip/a?b:c.md", "# Other"),
    ];
    let root = import(&mut w, &home, &source);
    let files = w.export_markdown(&root, true).unwrap().files;
    let links = &files[0].text;
    let expected = "(Trip/Plan%232%20%2520.md) [other](Trip/Other.md)";
    assert!(links.contains(expected), "{links}");
    let paths = files
        .iter()
        .map(|f| (f.path.as_str(), f.text.as_str()))
        .collect::<Vec<_>>();
    let again = import(&mut w, &home, &paths);
    let alone = w.export_markdown(&again, false).unwrap();
    assert!(alone.files[0].text.contains("(Plan%232%20%2520.md)"));
}

#[test]
fn exact_markdown_extensions_win_over_the_shared_stem() {
    let mut w = workspace();
    let home = area(&mut w, "Private");
    let files = [
        ("A.md", "[one](Guide.md) [two](Guide.markdown)"),
        ("Guide.md", "# Short"),
        ("Guide.markdown", "# Long"),
    ];
    let index = import(&mut w, &home, &files);
    let links = &w.export_markdown(&index, false).unwrap().files[0].text;
    assert!(links.contains("[one](Short.md) [two](Long.md)"), "{links}");
}

fn exported_table(w: &mut Workspace, page: &PageId) -> Vec<Vec<String>> {
    let file = &w.export_markdown(page, false).unwrap().files[0];
    liquid_core::parse_markdown(&file.text)
        .into_iter()
        .find_map(|item| match item {
            MarkdownItem::Table(rows) => Some(rows),
            _ => None,
        })
        .unwrap()
}

#[test]
fn markdown_shows_the_same_calculation_error_as_the_table() {
    use liquid_core::{Cell, FieldKind, Value};
    let (mut w, _, page) = private_page("Report");
    let (table, _) = table(&mut w, &page, "Costs");
    let count = field(&mut w, &table, "Units", FieldKind::Number);
    let price = field(&mut w, &table, "Price", FieldKind::Formula);
    apply(
        &mut w,
        formula_change(&table, &price, &format!("100 / {{{count}}}")),
    )
    .unwrap();
    for n in [2.0, 0.0] {
        filled_row(&mut w, &table, &count, Cell::Number(n));
    }
    let rows = w.rows(&table, &all()).unwrap().rows;
    let error = &rows[1]
        .computed
        .iter()
        .find(|(id, _)| id == &price)
        .unwrap()
        .1;
    assert!(matches!(error, Value::Error(_)));
    let table = exported_table(&mut w, &page);
    assert_eq!(table[1][2], "50");
    assert_eq!(table[2][2], error.to_string());
}

#[test]
fn equivalent_file_names_get_distinct_export_paths() {
    let mut w = workspace();
    let home = area(&mut w, "Private");
    let root = import(
        &mut w,
        &home,
        &[
            ("Trip.md", ""),
            ("Trip/a.md", "# Café\n\nOne"),
            ("Trip/b.md", "# CAFE\u{301}\n\nTwo"),
        ],
    );
    let files = w.export_markdown(&root, true).unwrap().files;
    assert_eq!(files[1].path, "Trip/Café.md");
    assert_eq!(files[2].path, "Trip/CAFE\u{301} 2.md");
}

#[test]
fn selected_folders_keep_their_own_pages_and_links() {
    let mut w = workspace();
    let home = area(&mut w, "Private");
    let files = [
        (
            "Notes/Index.md",
            "[mine](Caf%C3%A9.md) [plain](Café) [missing](Budget.md) [literal](Caf%25C3%25A9.md)",
        ),
        ("Notes/Café.md", "# Here"),
        ("Notes/Budget.md", "# Unrelated"),
        ("Notes/Caf%C3%A9.md", "# Literal"),
    ];
    let change = Mutation::ImportMarkdown {
        roots: vec![0, 0, 2, 0],
        area: home.clone(),
        parent: None,
        files: files
            .into_iter()
            .map(|(path, text)| MarkdownFile {
                path: path.into(),
                text: text.into(),
            })
            .collect(),
        images: vec![],
    };
    apply(&mut w, change).unwrap();
    let pages = w.pages(&home).unwrap();
    let page = |title| pages.iter().find(|p| p.title == title).unwrap();
    assert_eq!(page("Index").parent, page("Here").parent);
    assert_ne!(page("Index").parent, page("Unrelated").parent);
    let links = &w.export_markdown(&page("Index").id, false).unwrap().files[0].text;
    for link in [
        "[mine](Here.md)",
        "[plain](Here.md)",
        "[missing](Budget.md)",
        "[literal](Literal.md)",
    ] {
        assert!(links.contains(link), "{links}");
    }
    for target in [
        "%2e%2e/Outside.md",
        "Notes%2fIndex.md",
        "Notes%5CIndex.md",
        "%FF.md",
    ] {
        assert_eq!(liquid_core::resolve_markdown_path("Index.md", target), None);
    }
}

#[test]
fn a_title_and_a_media_block_keep_their_links_in_the_body() {
    let mut w = workspace();
    let home = area(&mut w, "Private");
    let mut media = file(&mut w, "map.png");
    media.media_type = "image/png".into();
    let change = Mutation::ImportMarkdown {
        roots: vec![0],
        area: home,
        parent: None,
        files: vec![MarkdownFile {
            path: "Trip.md".into(),
            text:
                "# [Guide](https://example.org/guide)\n\n[![Map](map.png)](https://example.org/map)"
                    .into(),
        }],
        images: vec![liquid_core::MarkdownImage {
            path: "/0/map.png".into(),
            media,
        }],
    };
    let root = id_of!(Page, created(&mut w, change));
    let export = w.export_markdown(&root, false).unwrap();
    assert_eq!(export.left_out[0].kind, BlockKind::Media);
    let text = &export.files[0].text;
    assert!(text.starts_with("# Guide\n"));
    assert!(
        text.contains("[Guide](https://example.org/guide)"),
        "{text}"
    );
    assert!(text.contains("[Map](https://example.org/map)"), "{text}");
}

#[test]
fn table_cells_keep_literal_codes_and_link_destinations() {
    let mut w = workspace();
    let home = area(&mut w, "Private");
    let source = "| Product | \\*Code\\* |\n| --- | --- |\n| [Portal](https://example.org/portal) | A123 |\n| Special | \\*123\\*\\|x |\n";
    let root = import(&mut w, &home, &[("Stock.md", source)]);
    let rows = exported_table(&mut w, &root);
    assert_eq!(rows[0][1], "*Code*");
    assert!(rows[1][0].contains("Portal"));
    assert!(rows[1][0].contains("https://example.org/portal"));
    assert_eq!(rows[1][1], "A123");
    assert_eq!(rows[2][1], "*123*|x");
}

#[test]
fn heading_preserves_closing_hashes() {
    for title in ["Order #42", "Order #", "Order ###", "#"] {
        let (mut w, _, page) = private_page(title);
        let file = &w.export_markdown(&page, false).unwrap().files[0];
        let heading = lines(liquid_core::parse_markdown(&file.text));
        assert_eq!(heading[0].runs[0].0, title);
    }
}
