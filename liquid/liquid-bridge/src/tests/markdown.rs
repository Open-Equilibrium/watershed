use super::space::{Space, query};
use crate::api::markdown::{
    BridgePastedKind, chat_markdown, chat_markdown_tasks, markdown_of, pasted_markdown,
};
use crate::api::section::{BridgeMark, BridgeMarkKind, BridgeParagraph, BridgeRun};
use crate::api::workspace::{BridgeBlockKind, BridgeTextStyle};

fn import(space: &Space, path: String) -> Result<String, String> {
    space.import_markdown(space.area.clone(), None, vec![path])
}

#[test]
fn a_chosen_folder_imports_with_its_images_and_leaves_out_ones_outside_it() {
    let space = Space::new("markdown");
    space.file("secret.png", "not chosen");
    space.file("Trip/img/map.png", "png bytes");
    space.file("Trip/.git/HEAD.md", "hidden");
    space.file("Trip/notes.txt", "not Markdown");
    let text = "# Porto\n\n![Map](img/map.png)\n\n![Out](../secret.png)\n";
    space.file("Trip/Porto.md", text);
    let chosen = space.folder.0.join("files/Trip");
    let trip = import(&space, chosen.to_string_lossy().into()).unwrap();
    let pages = space.pages();
    let porto = pages.iter().find(|page| page.title == "Porto").unwrap();
    assert_eq!((pages.len(), porto.parent.as_ref()), (3, Some(&trip)));
    let porto = &porto.id;
    let views = space.find(query!(Views, page = porto)).views;
    let kinds: Vec<_> = views.iter().map(|view| view.kind).collect();
    assert_eq!(kinds, [BridgeBlockKind::Media, BridgeBlockKind::Section]);
    let media = space.find(query!(Media, page = porto, block = &views[0].block));
    let image = space.read_attachment(media.media.unwrap().attachment);
    assert_eq!(image.unwrap(), b"png bytes");

    let escaped = r"!\[Out\](../secret.png)";
    let (first, last) = (views[1].id.clone(), views[1].id.clone());
    let copied = space.markdown_of_views(porto.clone(), first, last).unwrap();
    assert_eq!(copied.trim(), escaped);
    let export = space.export_markdown(trip, true).unwrap();
    let paths: Vec<_> = export.files.iter().map(|file| &*file.path).collect();
    assert_eq!(paths.len(), 2);
    assert!(export.files.iter().any(|file| file.text.contains(escaped)));
    let left = &export.left_out[0];
    assert_eq!((left.kind, &*left.name), (BridgeBlockKind::Media, "Map"));
}

#[test]
fn an_import_over_a_limit_or_refused_by_the_workspace_keeps_no_image() {
    let space = Space::new("markdown-refused");
    let sized = |name: &str, size| {
        let path = space.file(name, "");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(size).unwrap();
        path
    };
    let huge = import(&space, sized("Huge.md", 65 << 20)).unwrap_err();
    let refusal = "Liquid imports at most 64 MiB of Markdown at once (MAX_IMPORT_TEXT).";
    assert_eq!(huge, refusal);

    space.file("small.png", "small image");
    let probe = Space::new("markdown-probe");
    let small = probe.add_bytes(b"small image".to_vec()).unwrap();
    let mut text = String::from("![Small](small.png)\n");
    let trip = space.file("Trip.md", &text);
    let nowhere = space.import_markdown(space.area.clone(), Some(space.area.clone()), vec![trip]);
    assert!(nowhere.is_err());
    assert!(space.read_attachment(small.clone()).is_err());
    for number in 1..=4 {
        sized(&format!("big{number}.png"), 256 << 20);
        text.push_str(&format!("\n![Big](big{number}.png)\n"));
    }
    let refusal = "Liquid copies at most 1 GiB of images in one import (MAX_IMPORT_IMAGES).";
    let trip = space.file("Trip.md", &text);
    assert_eq!(import(&space, trip).unwrap_err(), refusal);
    assert!(space.read_attachment(small).is_err());
}

#[test]
fn copied_text_comes_back_as_markdown_and_pasted_text_as_its_kinds() {
    let pasted = pasted_markdown(
        "**Plan**\n\n```sh\nmeta serve\n```\n\n$$\nx^2\n$$".into(),
        true,
    );
    assert_eq!(pasted[0].kind, BridgePastedKind::Paragraph);
    let copied = markdown_of(vec![pasted[0].paragraph.clone()]);
    assert_eq!(copied.unwrap(), "**Plan**\n");
    let code = (pasted[1].kind, &*pasted[1].language, &*pasted[1].text);
    assert_eq!(code, (BridgePastedKind::Code, "sh", "meta serve"));
    assert_eq!(pasted[2].kind, BridgePastedKind::Math);

    let table = "| Item | Qty |\n| --- | --- |\n| Apples | 3 |";
    let chat = chat_markdown(table.into());
    assert_eq!((chat.len(), chat[0].kind), (1, BridgePastedKind::Table));
    assert_eq!(chat[0].text, "Item\tQty\nApples\t3");
    let ours = pasted_markdown(table.into(), true);
    assert!(ours.iter().all(|item| item.kind != BridgePastedKind::Table));
    assert_eq!(chat_markdown_tasks("- [ ] a\n- [x] b".into()).len(), 2);

    let run = |text: &str, marks| BridgeRun {
        text: text.into(),
        marks,
    };
    let value = BridgeMark {
        kind: BridgeMarkKind::Value,
        url: None,
        formula: Some("SUM(x)".into()),
        shown: Some("1284.5".into()),
    };
    let spent = BridgeParagraph {
        id: "budget".into(),
        style: BridgeTextStyle::Paragraph,
        indent: 0,
        runs: vec![run("Spent: ", vec![]), run("\u{fffc}", vec![value])],
    };
    assert_eq!(markdown_of(vec![spent]).unwrap(), "Spent: 1284.5\n");
}
