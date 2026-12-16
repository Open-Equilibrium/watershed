#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    AreaId, BlockKind, Created, Found, MarkdownFile, MarkdownImage, Mutation, PageId, TextMark,
    TextStyle,
};

fn file(path: &str, text: &str) -> MarkdownFile {
    MarkdownFile {
        path: path.into(),
        text: text.into(),
    }
}

fn import(
    workspace: &mut Workspace,
    area: &AreaId,
    files: Vec<MarkdownFile>,
    images: Vec<MarkdownImage>,
) -> PageId {
    let Created::Page(page) = created(
        workspace,
        Mutation::ImportMarkdown {
            area: area.clone(),
            parent: None,
            files,
            images,
        },
    ) else {
        panic!("a Page")
    };
    page
}

fn titled(workspace: &mut Workspace, area: &AreaId, title: &str) -> PageId {
    workspace
        .pages(area)
        .unwrap()
        .into_iter()
        .find(|page| page.title == title)
        .unwrap_or_else(|| panic!("a Page titled {title}"))
        .id
}

fn kinds(workspace: &mut Workspace, page: &PageId) -> Vec<BlockKind> {
    workspace
        .views(page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .map(|view| view.kind)
        .collect()
}

type Shown = Vec<(TextStyle, String, Vec<(String, Vec<TextMark>)>)>;

fn section(workspace: &mut Workspace, page: &PageId, index: usize) -> Shown {
    let view = workspace.views(page, 0, usize::MAX).unwrap()[index].clone();
    workspace
        .section(page, &view.block)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|paragraph| {
            (
                paragraph.style,
                paragraph.text(),
                paragraph
                    .runs
                    .iter()
                    .map(|run| (run.text.clone(), run.marks.clone()))
                    .collect(),
            )
        })
        .collect()
}

#[test]
fn an_exported_page_imports_again_as_the_same_page() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    let text = "# Trip to Lisbon\n\n## Plan\n\nFive **days**, *one* in ~~Faro~~ `Porto`: see [the guide](https://example.com), 2 * 3 = 6 and a_b.\n\n- Pack\n- [ ] Book the flat\n- [x] Renew the passport\n\n1. Fly\n2. Land\n\n> Tram 28 is crowded\n>\n> before ten\n\n---\n\n1999\\. was a year\n\n```rust\nlet x = 1;\n```\n\n$$\nx^2\n$$\n\n| City | Days |\n| --- | --- |\n| Lisbon | 5 |\n";
    let page = import(&mut workspace, &home, vec![file("Trip.md", text)], vec![]);
    let export = workspace.export_markdown(&page, false).unwrap();
    assert_eq!(export.files.len(), 1);
    assert_eq!(export.files[0].path, "Trip to Lisbon.md");
    assert_eq!(export.files[0].text, text);
    assert!(export.left_out.is_empty());
    let again = import(&mut workspace, &home, export.files, vec![]);
    assert_eq!(kinds(&mut workspace, &again), kinds(&mut workspace, &page));
    for index in 0..2 {
        assert_eq!(
            section(&mut workspace, &again, index),
            section(&mut workspace, &page, index)
        );
    }
}

#[test]
fn subpages_export_as_a_folder_whose_links_lead_to_their_files() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    import(
        &mut workspace,
        &home,
        vec![
            file("Trip.md", "See [day one](Trip/Day%20one.md)."),
            file("Trip/Day one.md", "Back to [the trip](../Trip.md)."),
        ],
        vec![],
    );
    let trip = titled(&mut workspace, &home, "Trip");
    block(
        &mut workspace,
        Mutation::AddWhiteboardBlock {
            id: None,
            page: trip.clone(),
            after: None,
        },
    );
    let alone = workspace.export_markdown(&trip, false).unwrap();
    assert_eq!(alone.files.len(), 1);
    assert_eq!(
        alone.left_out,
        [liquid_core::LeftOut {
            kind: BlockKind::Whiteboard,
            name: String::new()
        }]
    );
    let all = workspace.export_markdown(&trip, true).unwrap();
    let files: Vec<_> = all
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.text.as_str()))
        .collect();
    assert_eq!(
        files,
        [
            ("Trip.md", "# Trip\n\nSee [day one](Trip/Day%20one.md).\n"),
            (
                "Trip/Day one.md",
                "# Day one\n\nBack to [the trip](../Trip.md).\n"
            ),
        ]
    );
}

#[test]
fn nested_list_items_keep_their_indent_and_export_by_their_parents_marker_width() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    let text =
        "# Trip\n\n- Pack\n  - Shirts\n    - Socks\n- Book\n\n1. Fly\n   - Seat\n     1. Window\n";
    let page = import(&mut workspace, &home, vec![file("Trip.md", text)], vec![]);
    assert_eq!(indents(&mut workspace, &page, 0), [0, 1, 2, 0, 0, 1, 2]);
    let export = workspace.export_markdown(&page, false).unwrap();
    assert_eq!(export.files[0].text, text);
    let counted = "# Trip\n\n1. Fly\n   - Seat\n2. Land\n";
    let page = import(
        &mut workspace,
        &home,
        vec![file("Counted.md", counted)],
        vec![],
    );
    let export = workspace.export_markdown(&page, false).unwrap();
    assert_eq!(export.files[0].text, counted);
}

fn indents(workspace: &mut Workspace, page: &PageId, index: usize) -> Vec<u8> {
    let view = workspace.views(page, 0, usize::MAX).unwrap()[index].clone();
    workspace
        .section(page, &view.block)
        .unwrap()
        .unwrap()
        .iter()
        .map(|paragraph| paragraph.indent)
        .collect()
}

#[test]
fn copied_blocks_are_written_as_markdown_in_page_order() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    let page = import(
        &mut workspace,
        &home,
        vec![file(
            "Trip.md",
            "# Trip\n\nPlan\n\n- Pack\n  - Socks\n\n```rust\nlet x = 1;\n```\n\nLater\n",
        )],
        vec![],
    );
    let views = workspace.views(&page, 0, usize::MAX).unwrap();
    assert_eq!(views.len(), 3);
    assert_eq!(
        workspace
            .markdown_of_views(&page, &views[0].id, &views[2].id)
            .unwrap(),
        "Plan\n\n- Pack\n  - Socks\n\n```rust\nlet x = 1;\n```\n\nLater\n"
    );
    assert_eq!(
        workspace
            .markdown_of_views(&page, &views[2].id, &views[0].id)
            .unwrap_err(),
        liquid_core::Error::OutOfRange
    );
}

#[test]
fn copied_paragraphs_paste_back_with_their_styles_and_marks() {
    let lines = vec![
        liquid_core::MarkdownLine {
            style: TextStyle::Heading(2),
            indent: 0,
            runs: vec![("Plan".into(), vec![])],
        },
        liquid_core::MarkdownLine {
            style: TextStyle::Todo { done: false },
            indent: 0,
            runs: vec![
                ("Book ".into(), vec![]),
                ("the flat".into(), vec![TextMark::Bold]),
            ],
        },
    ];
    let copied = liquid_core::markdown_of(&lines);
    assert_eq!(copied, "## Plan\n\n- [ ] Book **the flat**\n");
    let pasted: Vec<_> = liquid_core::pasted_markdown(&copied, true)
        .into_iter()
        .map(|item| match item {
            liquid_core::MarkdownItem::Line(line) => line,
            other => panic!("a line, not {other:?}"),
        })
        .collect();
    assert_eq!(pasted, lines);
    let plain: Vec<_> =
        liquid_core::pasted_markdown("One\nTwo\n\n| a | b |\n| - | - |\n| 1 | 2 |", false)
            .into_iter()
            .map(|item| match item {
                liquid_core::MarkdownItem::Line(line) => line.text(),
                other => panic!("a line, not {other:?}"),
            })
            .collect();
    assert_eq!(
        plain,
        ["One", "Two", "| a | b |", "| --- | --- |", "| 1 | 2 |"]
    );
}

#[test]
fn raw_html_inside_a_quote_or_list_ends_with_it() {
    let lines = |text: &str| -> Vec<(TextStyle, String)> {
        liquid_core::parse_markdown(text)
            .into_iter()
            .filter_map(|item| match item {
                liquid_core::MarkdownItem::Line(line) => Some((line.style, line.text())),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        lines("> <div>x</div>\n\nAfter quote"),
        [
            (TextStyle::Quote, "<div>x</div>".into()),
            (TextStyle::Paragraph, "After quote".into())
        ]
    );
    assert_eq!(
        lines("- #### deep\n\nAfter"),
        [
            (TextStyle::Bullet, "#### deep".into()),
            (TextStyle::Paragraph, "After".into())
        ]
    );
    assert_eq!(
        lines("---\r\ntitle: x\r\n---\r\n\r\nBody"),
        [
            (TextStyle::Paragraph, "---\ntitle: x\n---".into()),
            (TextStyle::Paragraph, "Body".into())
        ]
    );
}

#[test]
fn files_differing_only_in_extension_or_case_all_become_pages() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    import(
        &mut workspace,
        &home,
        vec![
            file("a.md", "First"),
            file("a.markdown", "Second"),
            file("Plan.MD", "Third"),
        ],
        vec![],
    );
    let mut titles: Vec<_> = workspace
        .pages(&home)
        .unwrap()
        .into_iter()
        .map(|page| page.title)
        .collect();
    titles.sort();
    assert_eq!(titles, ["Plan", "a", "a"]);
}

#[test]
fn pasted_text_from_elsewhere_keeps_its_escapes_entities_and_indents() {
    let texts = |text: &str, ours: bool| -> Vec<String> {
        liquid_core::pasted_markdown(text, ours)
            .into_iter()
            .map(|item| match item {
                liquid_core::MarkdownItem::Line(line) => line.text(),
                other => panic!("a line, not {other:?}"),
            })
            .collect()
    };
    assert_eq!(
        texts(
            "regex \\d+\\.\\d and a\\_b, AT&amp;T\n\n    indented",
            false
        ),
        ["regex \\d+\\.\\d and a\\_b, AT&amp;T", "    indented"]
    );
    assert_eq!(texts("a\\_b and **c**", true), ["a_b and c"]);
}

#[test]
fn export_names_sibling_files_apart_regardless_of_case() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    import(
        &mut workspace,
        &home,
        vec![
            file("Trip.md", "Root"),
            file("Trip/Notes.md", "One"),
            file("Trip/x/notes.md", "Two"),
        ],
        vec![],
    );
    let trip = titled(&mut workspace, &home, "Trip");
    let x = titled(&mut workspace, &home, "x");
    apply(
        &mut workspace,
        Mutation::RenamePage {
            page: x,
            title: "notes".into(),
        },
    )
    .unwrap();
    let paths: Vec<_> = workspace
        .export_markdown(&trip, true)
        .unwrap()
        .files
        .into_iter()
        .map(|file| file.path)
        .collect();
    assert_eq!(
        paths,
        [
            "Trip.md",
            "Trip/Notes.md",
            "Trip/notes 2.md",
            "Trip/notes 2/notes.md"
        ]
    );
}

#[test]
fn an_imported_table_s_rows_are_found() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    import(
        &mut workspace,
        &home,
        vec![file(
            "Trip.md",
            "| City | Days |\n| --- | --- |\n| Lisbon | 5 |\n",
        )],
        vec![],
    );
    assert_eq!(workspace.search("lisbon", Found::Row, 10).unwrap().len(), 1);
}

#[test]
fn chat_task_markers_are_the_parsers_own_as_utf16_offsets_into_the_source() {
    let text = "---\r\ntitle: Ä\r\n---\r\n🙂\r\n\r\n    - [ ] code\r\n\r\n<!--\r\n- [ ] hidden\r\n-->\r\n\r\n- [ ] one\r\n- [X] two\r\n";
    let source: Vec<u16> = text.encode_utf16().collect();
    let markers: Vec<String> = liquid_core::chat_task_markers(text)
        .into_iter()
        .map(|at| String::from_utf16(&source[at..at + 9]).unwrap())
        .collect();
    assert_eq!(markers, ["[ ] one\r\n", "[X] two\r\n"]);
}

#[test]
fn a_link_to_a_block_exports_as_a_link_to_its_page() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    import(
        &mut workspace,
        &home,
        vec![file("Habits.md", "Daily.")],
        vec![],
    );
    let habits = titled(&mut workspace, &home, "Habits");
    import(
        &mut workspace,
        &home,
        vec![file(
            "Notes.md",
            &format!(
                "[the page](liquid://page/{habits})\n\n[the tracker](liquid://page/{habits}/b1)"
            ),
        )],
        vec![],
    );
    let notes = titled(&mut workspace, &home, "Notes");

    let text = workspace.export_markdown(&notes, false).unwrap().files[0]
        .text
        .clone();

    assert_eq!(
        text,
        "# Notes\n\n[the page](Habits.md)\n\n[the tracker](Habits.md)\n"
    );
}
