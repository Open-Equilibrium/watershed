#![allow(clippy::unwrap_used)]

mod common;

use std::path::Path;

use common::*;
use liquid_core::{
    Actor, Created, Document, Error, Found, MAX_FIELDS, MAX_SOURCE_FILE, Mutation, PageId,
    PersonId, Purge, Shown, SourceId, SourceKind, SourceTable, Store, list_source, read_source,
};

const BANK: &str = "Date,Text,Amount\n\
2026-11-01,REWE SAGT DANKE,-84.20\n\
2026-10-30,STADTWERKE,-96.00\n\
2026-10-24,GEHALT,\"+3,200.00\"\n";

fn write(folder: &Folder, name: &str, bytes: impl AsRef<[u8]>) -> String {
    let path = folder.0.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().into()
}

fn add(w: &mut Workspace, parent: &PageId, path: &str) -> SourceId {
    let area = w.areas().unwrap()[0].id.clone();
    let added = w.add_source(&owner(), &area, Some(parent), path).unwrap();
    let Some(Created::Source(source)) = added.created else {
        panic!("a Source")
    };
    source
}

fn table_of(root: &Path, name: &str) -> SourceTable {
    let Shown::Table(table) = read_source(root, name).unwrap().shown else {
        panic!("a table")
    };
    table
}

fn traces(w: Workspace, documents: &[Document], words: &[&str]) -> (Vec<bool>, Workspace) {
    let mut store = w.into_store();
    let chunks = documents.iter().map(|document| store.chunks(document));
    let bytes: Vec<u8> = chunks.flat_map(|chunks| chunks.unwrap().concat()).collect();
    let mut w = Workspace::open(store).unwrap();
    let records = serde_json::to_string(&w.history(None, 100).unwrap()).unwrap();
    let within = |word: &&str| {
        let stored = bytes
            .windows(word.len())
            .any(|part| part == word.as_bytes());
        stored || records.contains(*word)
    };
    (words.iter().map(within).collect(), w)
}

#[test]
fn a_file_source_lists_beside_the_pages_and_purges_without_a_trace() {
    let folder = Folder::new("file-source");
    let root = folder.0.to_str().unwrap();
    let path = write(&folder, "bank-export.csv", BANK);
    let (mut w, area, page) = private_page("Household budget");
    let source = add(&mut w, &page, &path);
    let listed = w.sources(&area).unwrap().remove(0);
    assert_eq!((&listed.id, listed.kind), (&source, SourceKind::File));
    assert_eq!(listed.name, "bank-export.csv");
    assert_eq!(w.source_path(&source).unwrap(), Some(path));
    for (query, hits) in [("bank", 1), ("STADTWERKE", 0)] {
        assert_eq!(w.search(query, Found::Source, 10).unwrap().len(), hits);
    }

    let rename = Mutation::RenameSource {
        source: source.clone(),
        name: "Bank statement".into(),
    };
    apply(&mut w, rename).unwrap();
    let packing = common::page(&mut w, &area, "Packing list");
    let remove = Mutation::RemoveSource {
        source: source.clone(),
    };
    let removed = apply(&mut w, remove).unwrap().action;
    assert_eq!(entries(&mut w)[0].deleted_source, Some(source.clone()));
    let documents = [
        Document::Area(area.clone()),
        Document::Source(source.clone()),
    ];
    let words = ["bank-export.csv", "Bank statement", root];
    let (found, mut w) = traces(w, &documents, &words);
    assert_eq!(found, [true, true, false], "only the path stays local");

    let purge = Purge::Source(source.clone());
    let stranger = Actor::Person(PersonId::new("someone"));
    assert_eq!(w.purge(&stranger, &purge).unwrap_err(), Error::NotAllowed);
    w.purge(&owner(), &purge).unwrap();
    assert_eq!(w.source_path(&source).unwrap(), None);
    let (found, mut w) = traces(w, &documents, &words);
    assert_eq!(found, [false; 3]);

    let listed = entries(&mut w);
    assert_eq!(listed[0].title, "Deleted a Source for good");
    let mut kept = listed.iter();
    let removal = kept.find(|entry| entry.actions.contains(&removed)).unwrap();
    assert!(removal.purged && removal.deleted_source.is_none());
    let created = kept.next().unwrap();
    assert!(created.revertable);
    w.revert(&owner(), &created.actions).unwrap();
    let pages = w.pages(&area).unwrap();
    assert!(pages.iter().all(|page| page.id != packing));
}

#[test]
fn deleting_a_deleted_page_for_good_deletes_the_sources_under_it_too() {
    let folder = Folder::new("page-for-good");
    let path = write(&folder, "bank-export.csv", BANK);
    let (mut w, area, page) = private_page("Household budget");
    let mut parent = page.clone();
    let mut sources = Vec::new();
    for _ in 0..3 {
        sources.push(add(&mut w, &parent, &path));
        let nested = Mutation::CreatePage {
            table: None,
            id: None,
            area: area.clone(),
            parent: Some(parent),
            title: "Statements".into(),
        };
        let Created::Page(nested) = created(&mut w, nested) else {
            panic!("a Page")
        };
        parent = nested;
    }
    let delete = Mutation::DeletePage { page: page.clone() };
    apply(&mut w, delete).unwrap();
    for source in &sources {
        assert!(w.source_path(source).unwrap().is_some());
    }
    w.purge(&owner(), &Purge::Page(page)).unwrap();
    for source in &sources {
        assert_eq!(w.source_path(source).unwrap(), None);
    }
    let mut store = w.into_store();
    for source in sources {
        assert!(store.chunks(&Document::Source(source)).unwrap().is_empty());
    }
}

#[test]
fn a_folder_source_shows_its_files_and_nothing_outside_it() {
    let folder = Folder::new("folder-source");
    write(&folder, "docs/packing-list.md", "# Packing list\n");
    write(&folder, "docs/schema.sql", "CREATE TABLE t (x INT);");
    write(&folder, "docs/drafts/idea.txt", "later");
    write(&folder, "docs/.hidden", "x");
    let secret = write(&folder, "secret.txt", "outside");
    let docs = folder.0.join("docs");
    let (mut w, area, page) = private_page("Household budget");
    let source = add(&mut w, &page, docs.to_str().unwrap());
    assert_eq!(w.sources(&area).unwrap()[0].kind, SourceKind::Folder);

    let root = w.source_root(&source).unwrap();
    let names = |inside: &str| -> Vec<(String, bool)> {
        let entries = list_source(&root, inside).unwrap().into_iter();
        entries.map(|entry| (entry.name, entry.folder)).collect()
    };
    let expected = [
        ("drafts", true),
        ("packing-list.md", false),
        ("schema.sql", false),
    ];
    assert_eq!(
        names(""),
        expected.map(|(name, folder)| (name.to_string(), folder))
    );
    assert_eq!(names("drafts"), [("idea.txt".into(), false)]);
    let text = Shown::Text("# Packing list\n".into());
    for (name, shown) in [("packing-list.md", text), ("schema.sql", Shown::Other)] {
        assert_eq!(w.source_file(&source, name).unwrap().shown, shown);
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&secret, docs.join("link.txt")).unwrap();
    let outside = [
        "../secret.txt",
        "drafts/../../secret.txt",
        "drafts/../packing-list.md",
        &secret,
        "link.txt",
    ];
    for outside in outside {
        let refused = w.source_file(&source, outside).unwrap_err();
        assert_eq!(refused, Error::NotFound, "{outside}");
    }
}

#[test]
fn a_file_past_50_mib_is_refused_and_a_moved_file_is_located_again() {
    let folder = Folder::new("large-source");
    let path = write(&folder, "big.txt", "");
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_len(MAX_SOURCE_FILE + 1).unwrap();
    let (mut w, _, page) = private_page("Household budget");
    let source = add(&mut w, &page, &path);
    assert_eq!(w.source_file(&source, "").unwrap_err(), Error::TooLarge);

    let moved = write(&folder, "moved.txt", "here");
    std::fs::remove_file(&path).unwrap();
    assert_eq!(w.source_file(&source, "").unwrap_err(), Error::NotFound);
    w.locate_source(&owner(), &source, &moved).unwrap();
    let shown = w.source_file(&source, "").unwrap().shown;
    assert_eq!(shown, Shown::Text("here".into()));
}

#[test]
fn delimited_files_read_as_typed_tables_in_any_common_encoding() {
    let folder = Folder::new("tables");
    let utf_16: Vec<u8> = "\u{feff}Stück\n2\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    type Case<'a> = (
        &'a str,
        &'a [u8],
        &'a [(&'a str, bool)],
        &'a [&'a [&'a str]],
    );
    let cases: [Case; 6] = [
        (
            "bank.csv",
            BANK.as_bytes(),
            &[("Date", false), ("Text", false), ("Amount", true)],
            &[
                &["2026-11-01", "REWE SAGT DANKE", "-84.20"],
                &["2026-10-30", "STADTWERKE", "-96.00"],
                &["2026-10-24", "GEHALT", "+3,200.00"],
            ],
        ),
        (
            "quoted.csv",
            b"Name\n\"\"\n\nBob\n\"\"",
            &[("Name", false)],
            &[&[""], &["Bob"], &[""]],
        ),
        (
            "comma.csv",
            b"Text;Betrag;\n\"a \"\"b\"\"\";1.200,50\n",
            &[("Text", false), ("Betrag", true), ("Column 3", false)],
            &[&["a \"b\"", "1.200,50", ""]],
        ),
        (
            "tab.tsv",
            b"a\ta\n1,5\t12,34\n",
            &[("a", false), ("a", false)],
            &[&["1,5", "12,34"]],
        ),
        ("latin.csv", b"St\xfcck\n1\n", &[("Stück", true)], &[&["1"]]),
        ("utf16.csv", &utf_16, &[("Stück", true)], &[&["2"]]),
    ];
    for (name, bytes, columns, rows) in cases {
        write(&folder, name, bytes);
        let table = table_of(&folder.0, name);
        let read = table.columns.iter();
        assert!(
            read.map(|column| (column.name.as_str(), column.number))
                .eq(columns.iter().copied()),
            "{table:?}"
        );
        assert_eq!(table.rows, rows, "{name}");
    }
    let twins = table_of(&folder.0, "tab.tsv").columns;
    assert_ne!(twins[0].id, twins[1].id);

    let header: Vec<String> = (0..=MAX_FIELDS).map(|at| format!("c{at}")).collect();
    write(&folder, "wide.csv", format!("{}\n1\n", header.join(",")));
    let refused = read_source(&folder.0, "wide.csv").unwrap_err();
    assert_eq!(refused, Error::TooLarge);
}

#[cfg(unix)]
#[test]
fn a_named_pipe_named_like_a_csv_is_refused_without_waiting_for_a_writer() {
    let folder = Folder::new("pipe-source");
    let pipe = folder.0.join("x.csv");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let (sent, received) = std::sync::mpsc::channel();
    let root = folder.0.clone();
    std::thread::spawn(move || {
        let _ = sent.send(read_source(&root, "x.csv"));
    });
    let read = received
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the pipe was opened and waited for a writer");
    assert_eq!(read.unwrap_err(), Error::WrongKind);
}
