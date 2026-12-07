use crate::api::markdown::{BridgePastedKind, chat_markdown, markdown_of, pasted_markdown};
use crate::api::section::{BridgeMark, BridgeMarkKind, BridgeParagraph, BridgeRun};
use crate::api::workspace::BridgeTextStyle;
use crate::api::workspace::{BridgeBlockKind, BridgeMutation, BridgeMutationKind, BridgeQueryKind};

use super::workspace::{mutation, open, query, query_on, views};

#[test]
fn a_chosen_folder_imports_with_its_images_and_leaves_out_ones_outside_it() {
    let (folder, workspace) = open("markdown");
    let area = workspace
        .apply(BridgeMutation {
            text: Some("Notes".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap()
        .area
        .unwrap();
    let chosen = folder.0.join("Trip");
    std::fs::create_dir_all(chosen.join("img")).unwrap();
    std::fs::create_dir_all(chosen.join(".git")).unwrap();
    std::fs::write(chosen.join("img/map.png"), b"png bytes").unwrap();
    std::fs::write(folder.0.join("secret.png"), b"not chosen").unwrap();
    std::fs::write(chosen.join(".git/HEAD.md"), b"hidden").unwrap();
    std::fs::write(
        chosen.join("Lisbon.md"),
        "# Lisbon\n\n![Map](img/map.png)\n\n![Out](../secret.png)\n",
    )
    .unwrap();
    std::fs::write(chosen.join("notes.txt"), b"not Markdown").unwrap();

    let page = workspace
        .import_markdown(area.clone(), None, vec![chosen.to_string_lossy().into()])
        .unwrap();
    let pages = workspace
        .query(crate::api::workspace::BridgeQuery {
            area: Some(area),
            ..query(BridgeQueryKind::Pages)
        })
        .unwrap()
        .pages;
    let titles: Vec<_> = pages.iter().map(|page| page.title.as_str()).collect();
    assert_eq!(titles, ["Trip", "Lisbon"]);
    assert_eq!(page, pages[0].id);
    let lisbon = &pages[1].id;
    let shown = views(&workspace, lisbon);
    let kinds: Vec<_> = shown.iter().map(|view| view.kind).collect();
    assert_eq!(kinds, [BridgeBlockKind::Media, BridgeBlockKind::Section]);
    let media = workspace
        .query(query_on(lisbon, &shown[0].block, BridgeQueryKind::Media))
        .unwrap()
        .media
        .unwrap();
    assert_eq!(
        workspace.read_attachment(media.attachment).unwrap(),
        b"png bytes"
    );
    let section = workspace
        .query(query_on(lisbon, &shown[1].block, BridgeQueryKind::Section))
        .unwrap()
        .section;
    assert_eq!(section[0].runs[0].text, "![Out](../secret.png)");

    let export = workspace.export_markdown(lisbon.clone(), false).unwrap();
    assert_eq!(export.files[0].path, "Lisbon.md");
    assert_eq!(export.left_out[0].kind, BridgeBlockKind::Media);
    assert_eq!(export.left_out[0].name, "Map");
}

#[test]
fn copied_paragraphs_come_back_as_markdown_and_pasted_code_as_code() {
    let pasted = pasted_markdown("**Plan**\n\n```sh\nmeta serve\n```".into(), true);
    assert_eq!(pasted[0].kind, BridgePastedKind::Paragraph);
    assert_eq!(
        markdown_of(vec![pasted[0].paragraph.clone()]).unwrap(),
        "**Plan**\n"
    );
    assert_eq!(
        (
            pasted[1].kind,
            pasted[1].language.as_str(),
            pasted[1].text.as_str()
        ),
        (BridgePastedKind::Code, "sh", "meta serve")
    );
}

#[test]
fn a_value_copies_as_its_result() {
    let value = BridgeMark {
        kind: BridgeMarkKind::Value,
        url: None,
        formula: Some("SUM(x)".into()),
        shown: Some("1284.5".into()),
    };
    let paragraph = BridgeParagraph {
        id: "budget".into(),
        style: BridgeTextStyle::Paragraph,
        indent: 0,
        runs: vec![
            BridgeRun {
                text: "Spent: ".into(),
                marks: Vec::new(),
            },
            BridgeRun {
                text: "\u{fffc}".into(),
                marks: vec![value],
            },
        ],
    };
    assert_eq!(markdown_of(vec![paragraph]).unwrap(), "Spent: 1284.5\n");
}

#[test]
fn markdown_over_the_import_cap_is_refused_before_it_is_read() {
    let (folder, workspace) = open("markdown-cap");
    let area = workspace
        .apply(BridgeMutation {
            text: Some("Notes".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap()
        .area
        .unwrap();
    std::fs::create_dir_all(&folder.0).unwrap();
    let huge = folder.0.join("Huge.md");
    std::fs::File::create(&huge)
        .unwrap()
        .set_len(65 << 20)
        .unwrap();
    assert_eq!(
        workspace
            .import_markdown(area, None, vec![huge.to_string_lossy().into()])
            .unwrap_err(),
        "Liquid imports at most 64 MiB of Markdown at once (MAX_IMPORT_TEXT)."
    );
}

#[test]
fn an_import_that_fails_forgets_the_images_it_copied() {
    let (folder, workspace) = open("markdown-failed");
    let area = workspace
        .apply(BridgeMutation {
            text: Some("Notes".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap()
        .area
        .unwrap();
    std::fs::write(folder.0.join("map.png"), b"map bytes").unwrap();
    std::fs::write(folder.0.join("Trip.md"), "![Map](map.png)\n").unwrap();
    let copied = workspace.add_bytes(b"map bytes".to_vec()).unwrap();
    assert!(
        workspace
            .import_markdown(
                area.clone(),
                Some(area),
                vec![folder.0.join("Trip.md").to_string_lossy().into()],
            )
            .is_err()
    );
    assert!(workspace.read_attachment(copied).is_err());
}

#[test]
fn an_import_over_the_image_budget_copies_no_image() {
    let (folder, workspace) = open("markdown-budget");
    let area = workspace
        .apply(BridgeMutation {
            text: Some("Notes".into()),
            ..mutation(BridgeMutationKind::CreateArea)
        })
        .unwrap()
        .area
        .unwrap();
    std::fs::write(folder.0.join("small.png"), b"small image").unwrap();
    let mut markdown = String::from("![Small](small.png)\n");
    for number in 1..=4 {
        let name = format!("big{number}.png");
        std::fs::File::create(folder.0.join(&name))
            .unwrap()
            .set_len(256 << 20)
            .unwrap();
        markdown.push_str(&format!("\n![Big]({name})\n"));
    }
    std::fs::write(folder.0.join("Trip.md"), markdown).unwrap();
    let (_probe, probe) = open("markdown-budget-probe");
    let small = probe.add_bytes(b"small image".to_vec()).unwrap();

    assert_eq!(
        workspace
            .import_markdown(
                area,
                None,
                vec![folder.0.join("Trip.md").to_string_lossy().into()],
            )
            .unwrap_err(),
        "Liquid copies at most 1 GiB of images in one import (MAX_IMPORT_IMAGES)."
    );
    assert!(workspace.read_attachment(small).is_err());
}

#[test]
fn a_reply_keeps_each_table_whole_as_tab_split_rows() {
    let table = "| Item | Qty |\n| --- | --- |\n| Apples | 3 |";
    let chat = chat_markdown(table.into());
    assert_eq!(chat.len(), 1);
    assert_eq!(chat[0].kind, BridgePastedKind::Table);
    assert_eq!(chat[0].text, "Item\tQty\nApples\t3");
    let pasted = pasted_markdown(table.into(), true);
    assert!(
        pasted
            .iter()
            .all(|item| item.kind != BridgePastedKind::Table)
    );
}
