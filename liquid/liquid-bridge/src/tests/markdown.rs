use liquid_channel::{MAX_IMPORT_FILES, MAX_IMPORT_IMAGE, MAX_IMPORT_IMAGES, MAX_IMPORT_TEXT};
use liquid_core::Actor;
use serde_json::{Value, json};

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
    assert_eq!(copied.0.trim(), escaped);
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
    assert!(huge.contains("MAX_IMPORT_TEXT"));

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
    let trip = space.file("Trip.md", &text);
    assert!(
        import(&space, trip)
            .unwrap_err()
            .contains("MAX_IMPORT_IMAGES")
    );
    assert!(space.read_attachment(small).is_err());
}

#[test]
fn a_picture_shown_in_two_imported_files_is_asked_for_once_and_stands_on_both_pages() {
    let space = Space::new("markdown-shared");
    let owner = space.with_core(|core| core.owner().clone()).unwrap();
    let mut sent = String::new();
    for path in ["Trip.md", "Travel.md"] {
        let text = "![A](a.png)\n";
        let header = json!({"kind": "markdown", "path": path, "bytes": text.len()});
        sent.push_str(&format!("{header}\n{text}"));
    }
    let end = json!({"kind": "end"});
    sent.push_str(&format!("{end}\n{}\npng{end}\n", image("a.png", 3)));
    let mut asked = Vec::new();
    let done = space.door().import_within(
        &|_| Ok(Actor::Person(owner.clone())),
        &json!({"under": space.page}),
        &mut sent.as_bytes(),
        &mut asked,
        MAX_IMPORT_IMAGES,
    );
    let asked: Value = serde_json::from_slice(&asked).unwrap();
    let wanted = json!({"from": "Trip.md", "path": "a.png"});
    assert_eq!(asked, json!({"wants": [wanted]}));
    done.unwrap();
    for title in ["Trip", "Travel"] {
        let pages = space.pages();
        let page = &pages.iter().find(|page| page.title == title).unwrap().id;
        let views = space.find(query!(Views, page = page)).views;
        assert_eq!(views[0].kind, BridgeBlockKind::Media, "{title}");
    }
}

fn image(path: &str, bytes: u64) -> Value {
    json!({"kind": "image", "from": "Trip.md", "path": path, "bytes": bytes})
}

fn markdown(bytes: u64) -> Value {
    json!({"kind": "markdown", "path": "Trip.md", "bytes": bytes})
}

#[test]
fn records_sent_over_an_import_limit_are_refused_naming_it_and_keep_no_image() {
    let (body, picture) = ("![A](a.png)\n![B](b.png)\n", "small image");
    let first = |rest: Value| {
        vec![
            (markdown(body.len() as u64), body),
            (json!({"kind": "end"}), ""),
            (image("a.png", picture.len() as u64), picture),
            (rest, picture),
        ]
    };
    let deep = |folders: usize| {
        let path = |file: usize| format!("{file}/{}a.md", "b/".repeat(folders));
        let header = move |file| json!({"kind": "markdown", "path": path(file), "bytes": 0});
        (0..11)
            .map(move |file| (header(file), ""))
            .collect::<Vec<_>>()
    };
    let from = format!("{}.md", "a".repeat(4_000));
    let many: String = (0..2_200).map(|n| format!("![]({n}.png)\n")).collect();
    let asking = vec![
        (
            json!({"kind": "markdown", "path": from, "bytes": many.len()}),
            many.as_str(),
        ),
        (json!({"kind": "end"}), ""),
        (json!({"kind": "end"}), ""),
    ];
    let probe = Space::new("markdown-limits-probe");
    let small = probe.add_bytes(picture.into()).unwrap();
    let files = MAX_IMPORT_FILES as u64;
    let room = 2 * picture.len() as u64 - 1;
    for (records, room, limit, refusal) in [
        (
            vec![(markdown(0), ""); MAX_IMPORT_FILES + 1],
            MAX_IMPORT_IMAGES,
            files,
            "MAX_IMPORT_FILES",
        ),
        (
            vec![(markdown(MAX_IMPORT_TEXT + 1), "")],
            MAX_IMPORT_IMAGES,
            MAX_IMPORT_TEXT,
            "MAX_IMPORT_TEXT",
        ),
        (deep(2_044), MAX_IMPORT_IMAGES, 20_000, "MAX_IMPORT_PAGES"),
        (deep(2_050), MAX_IMPORT_IMAGES, 4_096, "MAX_IMPORT_PATH"),
        (asking, MAX_IMPORT_IMAGES, 8 << 20, "MAX_RESPONSE_BYTES"),
        (
            first(image("b.png", MAX_IMPORT_IMAGE + 1)),
            MAX_IMPORT_IMAGES,
            MAX_IMPORT_IMAGE,
            "MAX_IMPORT_IMAGE",
        ),
        (
            first(image("b.png", picture.len() as u64)),
            room,
            MAX_IMPORT_IMAGES,
            "MAX_IMPORT_IMAGES",
        ),
    ] {
        let space = Space::new("markdown-limits");
        let owner = space.with_core(|core| core.owner().clone()).unwrap();
        let sent: String = records
            .iter()
            .map(|(header, body)| format!("{header}\n{body}"))
            .collect();
        let under = json!({"under": space.page});
        let refused = space.door().import_within(
            &|_| Ok(Actor::Person(owner.clone())),
            &under,
            &mut sent.as_bytes(),
            &mut Vec::new(),
            room,
        );
        let failure = refused.unwrap_err();
        assert_eq!(
            (failure.code.as_str(), failure.limit),
            ("limit", Some(limit))
        );
        assert_eq!(failure.command.as_deref(), Some("page import"));
        assert!(failure.again.is_none() && failure.error.contains(refusal));
        assert_eq!(space.pages().len(), 1, "no Page is made");
        let kept = space.read_attachment(small.clone());
        assert!(kept.is_err(), "the copied image is forgotten");
    }
}

#[test]
fn copied_text_comes_back_as_markdown_and_pasted_text_as_its_kinds() {
    let pasted = pasted_markdown(
        "**Plan**\n\n```sh\nmeta serve\n```\n\n$$\nx^2\n$$".into(),
        true,
    );
    assert_eq!(pasted[0].kind, BridgePastedKind::Paragraph);
    let copied = markdown_of(vec![pasted[0].paragraph.clone()]);
    assert_eq!(copied.unwrap().0, "**Plan**\n");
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

    let pictures = chat_markdown("Before ![A plan](/tmp/plan.png) after\n\n![](a.png)".into());
    let shown: Vec<_> = pictures
        .iter()
        .map(|item| (item.kind, &*item.text, item.source.as_deref()))
        .collect();
    let line = (BridgePastedKind::Paragraph, "", None);
    let around = [0, 2].map(|at: usize| &*pictures[at].paragraph.runs[0].text);
    assert_eq!(around, ["Before ", " after"]);
    let picture = |alt, source| (BridgePastedKind::Image, alt, Some(source));
    let plan = picture("A plan", "/tmp/plan.png");
    assert_eq!(shown, [line, plan, line, picture("", "a.png")]);
    let ours = pasted_markdown("![A plan](/tmp/plan.png)".into(), true);
    assert_eq!(ours[0].paragraph.runs[0].text, "![A plan](/tmp/plan.png)");

    let run = |text: &str, marks| BridgeRun {
        text: text.into(),
        marks,
    };
    let value = BridgeMark {
        kind: BridgeMarkKind::Value,
        url: None,
        formula: Some("SUM(x)".into()),
        shown: Some("1284.5".into()),
        problem: None,
    };
    let spent = BridgeParagraph {
        id: "budget".into(),
        style: BridgeTextStyle::Paragraph,
        indent: 0,
        callout: None,
        runs: vec![run("Spent: ", vec![]), run("\u{fffc}", vec![value])],
    };
    assert_eq!(markdown_of(vec![spent]).unwrap().0, "Spent: 1284.5\n");
}

#[test]
fn each_chosen_document_imports_its_own_neighbouring_picture() {
    let space = Space::new("markdown-neighbours");
    let paths = ["A", "B"].map(|name| {
        space.file(&format!("{name}/plot.png"), name);
        space.file(&format!("{name}/{name}.md"), "![Photo](plot.png)")
    });
    space
        .import_markdown(space.area.clone(), None, paths.into())
        .unwrap();
    for title in ["A", "B"] {
        let pages = space.pages();
        let page = &pages.iter().find(|p| p.title == title).unwrap().id;
        let views = space.find(query!(Views, page = page)).views;
        let media = space.find(query!(Media, page = page, block = &views[0].block));
        assert_eq!(
            space
                .read_attachment(media.media.unwrap().attachment)
                .unwrap(),
            title.as_bytes()
        );
    }
}

#[test]
fn picked_links_prefer_siblings_and_fall_back_to_the_first_file() {
    let space = Space::new("markdown-linked-neighbours");
    let paths = ["A", "B", "C"]
        .into_iter()
        .flat_map(|name| {
            let index = space.file(
                &format!("{name}/index.md"),
                format!("# {name}\n\n[notes](notes.md)"),
            );
            let notes = (name != "C")
                .then(|| space.file(&format!("{name}/notes.md"), format!("# Notes {name}")));
            [Some(index), notes].into_iter().flatten()
        })
        .collect();
    space
        .import_markdown(space.area.clone(), None, paths)
        .unwrap();
    let pages = space.pages();
    for (name, target) in [("A", "A"), ("B", "B"), ("C", "A")] {
        let page = pages.iter().find(|p| p.title == name).unwrap();
        let exported = space.export_markdown(page.id.clone(), false).unwrap();
        let text = &exported.files[0].text;
        assert!(
            text.contains(&format!("(Notes%20{target}.md)")),
            "{name}: {text}"
        );
    }
}
