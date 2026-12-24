use super::space::{Space, all_of, every_entry, mutation, query};
use super::workspace::typed;
use crate::api::chart::{BridgeChartKind, BridgeChartSetup, BridgeChartValue};
use crate::api::database::BridgeGroupUnit;
use crate::api::section::BridgeSectionEditKind;
use crate::api::source::{
    BridgeFileView, BridgeRead, BridgeSourceFilter, BridgeSourceKind, BridgeSourceList,
    BridgeSourceRepository, BridgeSourceTab, BridgeSourceTabSetup,
};
use crate::api::workspace::{BridgeFound, BridgeResource, BridgeResourceKind};

#[test]
fn a_source_reads_its_files_and_says_why_one_is_not_read() {
    let space = Space::new("source-files");
    space.file("drafts/a.txt", "a");
    space.file("receipt.png", b"png bytes");
    space.file("notes.md", "# Notes");
    let big = space.file("scan.png", "");
    let large = std::fs::File::create(&big).unwrap();
    large.set_len(liquid_core::MAX_SOURCE_FILE + 1).unwrap();
    let files = space.folder.0.join("files");
    let add = |path: &str| {
        let area = space.area.clone();
        space.add_source(area, None, path.into()).unwrap()
    };
    let dir = add(files.to_str().unwrap());
    let listed = space.source_folder(dir.clone(), String::new()).unwrap();
    assert_eq!(listed.read, BridgeRead::Read);
    let names: Vec<_> = listed.entries.iter().map(|entry| &*entry.name).collect();
    assert_eq!(names, ["drafts", "notes.md", "receipt.png", "scan.png"]);
    let read = |path: &str| space.source_file(dir.clone(), path.into()).unwrap();
    let notes = read("notes.md");
    assert_eq!((notes.shown, notes.bytes), (BridgeFileView::Text, None));
    assert_eq!(notes.text.as_deref(), Some("# Notes"));
    let image = read("receipt.png");
    assert_eq!(image.shown, BridgeFileView::Image);
    assert_eq!(image.bytes.as_deref(), Some(&b"png bytes"[..]));
    assert_eq!(read("../../outside").read, BridgeRead::Missing);
    let drafts = files.join("drafts").to_str().unwrap().to_owned();
    for (path, name, read) in [
        (drafts, "drafts", BridgeRead::Unreadable),
        (big, "scan.png", BridgeRead::TooLarge),
    ] {
        let answer = space.source_file(add(&path), String::new()).unwrap();
        assert_eq!(answer.read, read);
        assert_eq!((answer.name.as_str(), answer.path), (name, path));
    }
}

#[test]
fn a_file_that_changed_reaches_what_follows_its_source_and_the_text_over_it() {
    let space = Space::new("source-changed");
    let page = &space.page;
    let spent = |sum: &str| space.file("bank.csv", format!("Day,Amount\n2026-11-01,{sum}\n"));
    let path = spent("900");
    let source = space
        .add_source(space.area.clone(), None, path.clone())
        .unwrap();
    let amount = space.source_file(source.clone(), String::new()).unwrap();
    let amount = &amount.columns[1].id;
    let text = space.make(mutation!(AddSection, page = page, text = ""));
    let text = text.block.unwrap();
    let mut write = typed(page, &text, 1, &format!("SUM({{{source}.{amount}}})"));
    write.edits[0].kind = BridgeSectionEditKind::Value;
    space.make(write);
    let of_source = BridgeResource {
        block: Some(source.clone()),
        ..all_of(BridgeResourceKind::Source)
    };
    let of_text = BridgeResource {
        page: Some(page.clone()),
        block: Some(text.clone()),
        ..all_of(BridgeResourceKind::Block)
    };
    let heard = [space.hear(1, of_source), space.hear(2, of_text)];
    let counts = || heard.each_ref().map(|heard| heard.lock().unwrap().len());
    let shown = || space.values_shown(page.clone(), text.clone()).unwrap();
    assert_eq!(shown(), std::slice::from_ref(&source));
    let before = counts();
    space.source_changed(source.clone()).unwrap();
    assert_eq!(counts(), [before[0] + 1, before[1]]);
    spent("950");
    space.source_changed(source.clone()).unwrap();
    assert_eq!(counts(), [before[0] + 2, before[1] + 1]);
    spent("970");
    shown();
    assert_eq!(counts(), [before[0] + 2, before[1] + 2]);
    space.locate_source(source.clone(), path).unwrap();
    space.source_changed(source).unwrap();
    assert_eq!(counts(), [before[0] + 3, before[1] + 2]);
}

#[test]
fn a_source_feeds_a_chart_moves_is_found_again_and_leaves_no_name_behind() {
    let space = Space::new("source");
    let (area, page) = (&space.area, &space.page);
    let csv = space.file(
        "bank-export.csv",
        "Date,Amount\n2026-11-01,-84.20\n2026-10-24,3200\n",
    );
    let notes = space.file("notes.md", "# Notes");
    let add = |path: &str| space.add_source(area.clone(), None, path.into()).unwrap();
    let (file, notes) = (add(&csv), add(&notes));
    let under = Some(page.clone());
    let moved = |source: &String, parent: Option<String>, after: Option<&String>| {
        space.move_source(source.clone(), parent, after.cloned())
    };
    moved(&notes, under.clone(), None).unwrap();
    moved(&file, under.clone(), Some(&notes)).unwrap();
    assert!(moved(&file, None, Some(&notes)).is_err());
    assert!(moved(&"not an id".into(), None, None).is_err());
    let listed = space.sources(area.clone()).unwrap();
    let names: Vec<_> = listed.iter().map(|source| &*source.name).collect();
    assert_eq!(names, ["notes.md", "bank-export.csv"]);
    assert!(listed.iter().all(|source| source.parent == under));
    assert_eq!(listed[1].kind, BridgeSourceKind::File);
    let hits = space.find(query!(Search, search = "bank")).hits;
    assert_eq!((hits[0].found, &hits[0].id), (BridgeFound::Source, &file));

    let read = || space.source_file(file.clone(), String::new()).unwrap();
    let table = read();
    assert_eq!(table.shown, BridgeFileView::Table);
    let chart = space.make(mutation!(AddChartBlock, page = page));
    let chart = chart.block.unwrap();
    let setup = BridgeChartSetup {
        kind: BridgeChartKind::Line,
        table: None,
        page: None,
        block: None,
        source: Some(file.clone()),
        group: Some(table.columns[0].id.clone()),
        value: BridgeChartValue::Sum,
        field: Some(table.columns[1].id.clone()),
        filters: Vec::new(),
        unit: Some(BridgeGroupUnit::Month),
        from: None,
        to: None,
        over_time: false,
        even: false,
    };
    let set = mutation!(SetChart, page = page, block = &chart, chart = setup.clone());
    space.make(set);
    let drawn = space.find(query!(Chart, page = page, block = &chart)).chart;
    let drawn = drawn.unwrap();
    assert_eq!(drawn.setup, setup);
    let points = drawn.points.iter();
    let points: Vec<_> = points.map(|point| (&*point.label, point.value)).collect();
    assert_eq!(points, [("2026-10-24", 3200.0), ("2026-11-01", -84.2)]);
    let users = space.source_users(file.clone()).unwrap();
    assert_eq!((&users[0].page, &users[0].block), (page, &chart));

    let found = space.folder.0.join("files/moved.csv");
    std::fs::rename(&csv, &found).unwrap();
    let found = found.to_str().unwrap().to_owned();
    assert_eq!(read().read, BridgeRead::Missing);
    space.locate_source(file.clone(), found.clone()).unwrap();
    assert_eq!(read().read, BridgeRead::Read);
    assert_eq!(
        space.source_path(file.clone()).unwrap().as_ref(),
        Some(&found)
    );
    let version = space.versions(page).remove(0).after;
    let preview = space.preview(page.clone(), version).unwrap();
    assert!(preview.locate_source(file.clone(), found).is_err());

    space.rename_source(file.clone(), "Bank".into()).unwrap();
    space.remove_source(file.clone()).unwrap();
    let removed = space.entries(every_entry()).remove(0);
    assert_eq!(removed.deleted_source.as_ref(), Some(&file));
    space.purge(None, None, Some(file), None).unwrap();
    let entries = space.entries(every_entry());
    assert_eq!(entries[0].title, "Deleted a Source for good");
    let history = format!("{entries:?}");
    assert!(!history.contains("bank-export.csv"));
    assert!(!history.contains(space.folder.0.to_str().unwrap()));
    assert_eq!(space.sources(area.clone()).unwrap().len(), 1);
}

#[test]
fn a_repository_keeps_its_name_its_view_tabs_and_the_host_it_reads_through() {
    let space = Space::new("repository-source");
    let repository = |owner: &str| BridgeSourceRepository {
        owner: owner.into(),
        name: "watershed".into(),
    };
    let first = repository("Open-Equilibrium");
    let added = space.add_repositories(space.area.clone(), None, vec![first.clone()]);
    let source = added.unwrap().remove(0);
    let named = || {
        let listed = space.sources(space.area.clone()).unwrap().remove(0);
        assert_eq!(listed.kind, BridgeSourceKind::Repository);
        listed.repository.unwrap()
    };
    assert_eq!(named(), first);
    let renamed = repository("open-equilibrium");
    space
        .follow_repository_rename(source.clone(), renamed.clone())
        .unwrap();
    assert_eq!(named(), renamed);
    let other = repository("fork");
    space
        .change_repository(source.clone(), other.clone())
        .unwrap();
    assert_eq!(named(), other);

    let list = BridgeSourceList::PullRequests;
    let pulls = || -> Vec<BridgeSourceTab> {
        let tabs = space.source_tabs(source.clone()).unwrap().into_iter();
        tabs.filter(|tab| tab.list == list).collect()
    };
    let names = || -> Vec<String> { pulls().into_iter().map(|tab| tab.name).collect() };
    assert_eq!(names(), ["Open", "Reviewing", "Authored", "Closed"]);
    let id = |name: &str| {
        let mut tabs = pulls().into_iter();
        tabs.find(|tab| tab.name == name).unwrap().id
    };
    let setup = BridgeSourceTabSetup {
        filters: vec![BridgeSourceFilter {
            field: "involvement".into(),
            value: "authored".into(),
        }],
        sort: None,
        hidden: Vec::new(),
        order: Vec::new(),
    };
    let after = Some(id("Open"));
    let mine = space
        .add_source_tab(source.clone(), after, list, "Mine".into(), setup.clone())
        .unwrap();
    assert_eq!(pulls()[1].setup, setup);
    space.remove_source_tab(source.clone(), mine).unwrap();
    space
        .move_source_tab(source.clone(), id("Closed"), None)
        .unwrap();
    assert_eq!(names(), ["Closed", "Open", "Reviewing", "Authored"]);
    let host = Some("build-box".to_owned());
    space
        .set_read_through(source.clone(), host.clone())
        .unwrap();
    assert_eq!(space.read_through(source).unwrap(), host);
}
