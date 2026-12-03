#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    AreaId, BlockKind, Cell, Created, Found, MarkdownFile, MarkdownImage, Media, Mutation, PageId,
    SectionEdit, TextMark, TextStyle,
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

fn texts(workspace: &mut Workspace, page: &PageId, index: usize) -> Vec<String> {
    section(workspace, page, index)
        .into_iter()
        .map(|(_, text, _)| text)
        .collect()
}

#[test]
fn a_file_becomes_a_page_of_sections_and_blocks_titled_by_its_heading() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    let text = "# Trip to Lisbon\n\n## Plan\n\nFive **days**, *one* in ~~Faro~~ `Porto`.\nSee [the guide](https://example.com).\n\n- Pack\n- [ ] Book the flat\n- [x] Renew the passport\n1. Fly\n\n> Tram 28 is crowded\n\n---\n\n#### Small print\n\n<b>raw</b>\n\n```rust\nlet x = 1;\n```\n\n$$\nx^2\n$$\n\n| City | Days |\n| --- | --- |\n| Lisbon | 5 |\n";
    let page = import(&mut workspace, &home, vec![file("Trip.md", text)], vec![]);
    assert_eq!(titled(&mut workspace, &home, "Trip to Lisbon"), page);
    assert_eq!(
        kinds(&mut workspace, &page),
        [
            BlockKind::Section,
            BlockKind::Section,
            BlockKind::Code,
            BlockKind::Math,
            BlockKind::Database
        ]
    );
    let first = section(&mut workspace, &page, 0);
    let styles: Vec<_> = first.iter().map(|(style, _, _)| *style).collect();
    assert_eq!(
        styles,
        [
            TextStyle::Heading(2),
            TextStyle::Paragraph,
            TextStyle::Bullet,
            TextStyle::Todo { done: false },
            TextStyle::Todo { done: true },
            TextStyle::Numbered,
            TextStyle::Quote,
        ]
    );
    assert_eq!(first[1].1, "Five days, one in Faro Porto. See the guide.");
    let marks: Vec<_> = first[1]
        .2
        .iter()
        .filter(|(_, marks)| !marks.is_empty())
        .cloned()
        .collect();
    assert_eq!(
        marks,
        [
            ("days".to_string(), vec![TextMark::Bold]),
            ("one".into(), vec![TextMark::Italic]),
            ("Faro".into(), vec![TextMark::Strike]),
            ("Porto".into(), vec![TextMark::Code]),
            (
                "the guide".into(),
                vec![TextMark::Link("https://example.com".into())]
            ),
        ]
    );
    assert_eq!(
        texts(&mut workspace, &page, 1),
        ["#### Small print", "<b>raw</b>"],
        "Markdown without a counterpart stays as its text"
    );
    let views = workspace.views(&page, 0, usize::MAX).unwrap();
    let code = workspace.code(&page, &views[2].block).unwrap().unwrap();
    assert_eq!(
        (code.text.as_str(), code.language.as_str()),
        ("let x = 1;", "rust")
    );
    assert_eq!(
        workspace.math(&page, &views[3].block).unwrap().as_deref(),
        Some("x^2")
    );
    let table = views[4].block.clone();
    let fields: Vec<_> = workspace
        .database(&table)
        .unwrap()
        .unwrap()
        .fields
        .into_iter()
        .map(|field| (field.id, field.name))
        .collect();
    assert_eq!(
        fields
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>(),
        ["City", "Days"]
    );
    let rows = workspace.rows(&table, &all()).unwrap().rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0]
            .cells
            .iter()
            .find(|(field, _)| *field == fields[1].0)
            .map(|(_, cell)| cell),
        Some(&Cell::Text("5".into()))
    );
}

#[test]
fn a_folder_becomes_a_page_tree_whose_links_lead_to_its_pages() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    import(
        &mut workspace,
        &home,
        vec![
            file("Trip.md", "See [day one](Trip/Day%20one.md#morning)."),
            file(
                "Trip/Day one.md",
                "Back to [the trip](../Trip.md) or [away](https://x.org).",
            ),
            file("Notes/Ideas.md", "Sintra"),
        ],
        vec![],
    );
    let pages = workspace.pages(&home).unwrap();
    let parent = |title: &str| {
        let page = pages.iter().find(|page| page.title == title).unwrap();
        page.parent.as_ref().map(|id| {
            pages
                .iter()
                .find(|page| &page.id == id)
                .unwrap()
                .title
                .clone()
        })
    };
    assert_eq!(parent("Trip"), None);
    assert_eq!(parent("Day one").as_deref(), Some("Trip"));
    assert_eq!(parent("Notes"), None);
    assert_eq!(parent("Ideas").as_deref(), Some("Notes"));
    let trip = titled(&mut workspace, &home, "Trip");
    let day = titled(&mut workspace, &home, "Day one");
    let link = |workspace: &mut Workspace, page: &PageId| {
        section(workspace, page, 0)[0]
            .2
            .iter()
            .flat_map(|(_, marks)| marks.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        link(&mut workspace, &trip),
        [TextMark::Link(format!("liquid://page/{day}"))]
    );
    assert_eq!(
        link(&mut workspace, &day),
        [
            TextMark::Link(format!("liquid://page/{trip}")),
            TextMark::Link("https://x.org".into())
        ]
    );
}

#[test]
fn a_local_image_becomes_media_and_a_missing_one_stays_as_text() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    let bytes = b"not really a png";
    let mut upload = workspace
        .begin_upload(&owner(), bytes.len() as u64)
        .unwrap();
    workspace.upload(&mut upload, bytes).unwrap();
    let attachment = workspace.finish_upload(upload).unwrap();
    import(
        &mut workspace,
        &home,
        vec![file(
            "notes/Trip.md",
            "Map:\n\n![Old town](img/map.png)\n\n![Gone](img/gone.png)\n",
        )],
        vec![MarkdownImage {
            path: "notes/img/map.png".into(),
            media: Media {
                name: "map.png".into(),
                media_type: "image/png".into(),
                attachment: attachment.id.clone(),
                size: bytes.len() as u64,
            },
        }],
    );
    let page = titled(&mut workspace, &home, "Trip");
    assert_eq!(
        kinds(&mut workspace, &page),
        [BlockKind::Section, BlockKind::Media, BlockKind::Section]
    );
    let views = workspace.views(&page, 0, usize::MAX).unwrap();
    assert_eq!(
        workspace
            .media(&page, &views[1].block)
            .unwrap()
            .unwrap()
            .attachment,
        attachment.id
    );
    assert_eq!(texts(&mut workspace, &page, 2), ["![Gone](img/gone.png)"]);
}

#[test]
fn an_import_is_one_action_that_undo_removes_and_search_finds() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    import(
        &mut workspace,
        &home,
        vec![
            file("Lisbon.md", "Tram 28 to Alfama"),
            file("Porto.md", "Ribeira"),
        ],
        vec![],
    );
    assert_eq!(
        workspace.search("alfama", Found::Text, 10).unwrap().len(),
        1
    );
    assert_eq!(workspace.search("porto", Found::Page, 10).unwrap().len(), 1);
    workspace.undo(&owner()).unwrap().unwrap();
    assert!(workspace.pages(&home).unwrap().is_empty());
    assert!(
        workspace
            .search("alfama", Found::Text, 10)
            .unwrap()
            .is_empty()
    );
    assert!(
        workspace
            .search("porto", Found::Page, 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn deleting_an_imported_page_s_earlier_versions_drops_its_markdown_from_history() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    import(
        &mut workspace,
        &home,
        vec![file("Secrets.md", "hunter2"), file("Other.md", "Kept")],
        vec![],
    );
    let page = titled(&mut workspace, &home, "Secrets");
    let block = workspace.views(&page, 0, usize::MAX).unwrap()[0]
        .block
        .clone();
    apply(&mut workspace, splice(&page, &block, 1, 7, "gone")).unwrap();
    workspace
        .purge(&owner(), &liquid_core::Purge::Page(page.clone()))
        .unwrap();
    let records = serde_json::to_string(&workspace.history(None, 100).unwrap()).unwrap();
    assert!(!records.contains("hunter2"));
    assert_eq!(texts(&mut workspace, &page, 0), ["gone"]);
    let other = titled(&mut workspace, &home, "Other");
    assert_eq!(texts(&mut workspace, &other, 0), ["Kept"]);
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

#[test]
fn a_toggle_exports_as_a_list_item_and_imports_as_one() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    let page = import(
        &mut workspace,
        &home,
        vec![file("Trip.md", "# Trip\n\nIntro\n\nPack\n")],
        vec![],
    );
    let block = workspace.views(&page, 0, usize::MAX).unwrap()[0]
        .block
        .clone();
    apply(
        &mut workspace,
        Mutation::EditSection {
            page: page.clone(),
            block,
            edits: vec![SectionEdit::Style {
                at: 0,
                style: TextStyle::Toggle { open: true },
            }],
        },
    )
    .unwrap();
    let export = workspace.export_markdown(&page, false).unwrap();
    assert_eq!(export.files[0].text, "# Trip\n\n- Intro\n\nPack\n");
    let again = import(&mut workspace, &home, export.files, vec![]);
    assert_eq!(texts(&mut workspace, &again, 0), ["Intro", "Pack"]);
    assert_eq!(section(&mut workspace, &again, 0)[0].0, TextStyle::Bullet);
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
fn history_keeps_an_import_s_file_names_without_their_text() {
    let mut workspace = workspace();
    let home = area(&mut workspace, "Private");
    import(
        &mut workspace,
        &home,
        vec![file("Lisbon.md", "hunter2")],
        vec![],
    );
    let records = serde_json::to_string(&workspace.history(None, 100).unwrap()).unwrap();
    assert!(!records.contains("hunter2"));
    assert!(records.contains("Lisbon.md"));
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
