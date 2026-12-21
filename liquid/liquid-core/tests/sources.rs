#![allow(clippy::unwrap_used)]

mod common;

use std::path::{Path, PathBuf};

use common::*;
use liquid_core::{
    Actor, Applied, AreaId, Created, Document, EntryQuery, Error, Found, MAX_FIELDS, Mutation,
    PageId, PersonId, Purge, Shown, SourceId, SourceKind, SourceTable, Store,
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("liquid-sources-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Private {
    workspace: Workspace,
    area: AreaId,
    page: PageId,
}

impl Private {
    fn new() -> Self {
        let (workspace, area, page) = private_page("Household budget");
        Self {
            workspace,
            area,
            page,
        }
    }

    fn edit(&mut self, mutation: Mutation) -> Result<Applied, Error> {
        apply(&mut self.workspace, mutation)
    }

    fn add(&mut self, path: &Path) -> SourceId {
        let applied = self
            .workspace
            .add_source(&owner(), &self.area, None, path.to_str().unwrap())
            .unwrap();
        let Some(Created::Source(source)) = applied.created else {
            panic!("a Source")
        };
        source
    }

    fn file(&mut self, source: &SourceId, path: &str) -> Shown {
        self.workspace.source_file(source, path).unwrap().shown
    }

    fn table(&mut self, source: &SourceId) -> SourceTable {
        let Shown::Table(table) = self.file(source, "") else {
            panic!("a table")
        };
        table
    }
}

const BANK: &str = "Date,Text,Amount\n\
2026-11-01,REWE SAGT DANKE,-84.20\n\
2026-10-30,STADTWERKE,-96.00\n\
2026-10-24,GEHALT,\"+3,200.00\"\n\
2026-10-30,KINO,-11.80\n";

fn replica(workspace: Workspace, documents: &[Document]) -> (Vec<u8>, Workspace) {
    let mut store = workspace.into_store();
    let bytes = documents
        .iter()
        .flat_map(|document| store.chunks(document).unwrap().concat())
        .collect();
    (bytes, Workspace::open(store).unwrap())
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[test]
fn a_file_source_lists_beside_the_pages_and_keeps_its_path_on_this_device() {
    let folder = Folder::new("file");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let source = private.add(&path);

    let listed = private.workspace.sources(&private.area).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (
            &listed[0].id,
            listed[0].name.as_str(),
            listed[0].kind.clone()
        ),
        (&source, "bank-export.csv", SourceKind::File)
    );
    assert_eq!(
        private.workspace.source_path(&source).unwrap().as_deref(),
        path.to_str()
    );
    let records = serde_json::to_string(&private.workspace.history(None, 100).unwrap()).unwrap();
    assert!(!records.contains(folder.0.to_str().unwrap()));

    let table = private.table(&source);
    let columns: Vec<_> = table
        .columns
        .iter()
        .map(|column| (column.name.as_str(), column.number))
        .collect();
    assert_eq!(
        columns,
        [("Date", false), ("Text", false), ("Amount", true)]
    );
    assert_eq!(table.rows[2], ["2026-10-24", "GEHALT", "+3,200.00"]);

    let hits = private.workspace.search("bank", Found::Source, 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert!(
        private
            .workspace
            .search("STADTWERKE", Found::Source, 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn deleting_a_removed_source_for_good_leaves_no_trace_and_keeps_the_other_history() {
    let folder = Folder::new("for-good");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let area = private.area.clone();
    let source = private.add(&path);
    private
        .edit(Mutation::RenameSource {
            source: source.clone(),
            name: "Bank statement".into(),
        })
        .unwrap();
    let packing = private
        .edit(Mutation::CreatePage {
            id: None,
            area: area.clone(),
            parent: None,
            title: "Packing list".into(),
        })
        .unwrap()
        .action;
    let removed = private
        .edit(Mutation::RemoveSource {
            source: source.clone(),
        })
        .unwrap()
        .action;
    let entries = |workspace: &mut Workspace| {
        workspace
            .entries(&EntryQuery {
                page: None,
                actor: None,
                origin: None,
                before: None,
                block: None,
                agents: false,
                to_review: false,
                limit: 10,
            })
            .unwrap()
            .entries
    };
    assert_eq!(
        entries(&mut private.workspace)[0].deleted_source,
        Some(source.clone())
    );

    let stranger = Actor::Person(PersonId::new("someone"));
    assert_eq!(
        private
            .workspace
            .purge(&stranger, &Purge::Source(source.clone()))
            .unwrap_err(),
        Error::NotAllowed
    );
    private
        .workspace
        .purge(&owner(), &Purge::Source(source.clone()))
        .unwrap();

    assert_eq!(private.workspace.source_path(&source).unwrap(), None);
    let records = serde_json::to_string(&private.workspace.history(None, 100).unwrap()).unwrap();
    assert!(!records.contains("bank-export.csv"));
    assert!(!records.contains("Bank statement"));
    assert!(!records.contains(folder.0.to_str().unwrap()));
    let (stored, mut workspace) = replica(
        private.workspace,
        &[
            Document::Area(area.clone()),
            Document::Source(source.clone()),
        ],
    );
    assert!(!contains(&stored, "bank-export.csv"));
    assert!(!contains(&stored, "Bank statement"));
    assert!(!contains(&stored, folder.0.to_str().unwrap()));

    let listed = entries(&mut workspace);
    assert_eq!(listed[0].title, "Deleted a Source for good");
    let removal = listed
        .iter()
        .find(|entry| entry.actions.contains(&removed))
        .unwrap();
    assert!(removal.purged);
    assert_eq!(removal.deleted_source, None);
    let packing = listed
        .iter()
        .find(|entry| entry.actions.contains(&packing))
        .unwrap();
    assert!(packing.revertable);
    let packing = packing.actions[0].clone();
    workspace
        .revert(&owner(), std::slice::from_ref(&packing))
        .unwrap();
    let titles: Vec<_> = workspace
        .pages(&area)
        .unwrap()
        .into_iter()
        .map(|page| page.title)
        .collect();
    assert_eq!(titles, ["Household budget"]);
}

#[test]
fn deleting_a_deleted_page_for_good_deletes_the_sources_under_it_too() {
    let folder = Folder::new("page-for-good");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let area = private.area.clone();
    let page = private.page.clone();
    let nest = |private: &mut Private, parent: &PageId| {
        let nested = Mutation::CreatePage {
            id: None,
            area: area.clone(),
            parent: Some(parent.clone()),
            title: "Statements".into(),
        };
        let Some(Created::Page(nested)) = private.edit(nested).unwrap().created else {
            panic!("a Page")
        };
        nested
    };
    let child = nest(&mut private, &page);
    let grandchild = nest(&mut private, &child);
    let sources = [&page, &child, &grandchild].map(|parent| {
        let added = private
            .workspace
            .add_source(&owner(), &area, Some(parent), path.to_str().unwrap())
            .unwrap();
        let Some(Created::Source(source)) = added.created else {
            panic!("a Source")
        };
        source
    });
    private
        .edit(Mutation::DeletePage { page: page.clone() })
        .unwrap();
    for source in &sources {
        assert!(private.workspace.source_path(source).unwrap().is_some());
    }

    private
        .workspace
        .purge(&owner(), &Purge::Page(page.clone()))
        .unwrap();

    for source in &sources {
        assert_eq!(private.workspace.source_path(source).unwrap(), None);
    }
    let (bytes, _) = replica(private.workspace, &sources.map(Document::Source));
    assert!(bytes.is_empty());
}

#[test]
fn a_folder_source_shows_its_files_and_nothing_outside_it() {
    let folder = Folder::new("folder");
    folder.write("docs/packing-list.md", "# Packing list\n\n- Passport\n");
    folder.write("docs/schema.sql", "CREATE TABLE t (x INT);");
    folder.write("docs/drafts/idea.txt", "later");
    folder.write("docs/.hidden", "x");
    folder.write("secret.txt", "outside");
    let mut private = Private::new();
    let source = private.add(&folder.0.join("docs"));
    assert_eq!(
        private.workspace.sources(&private.area).unwrap()[0].kind,
        SourceKind::Folder
    );

    let entries =
        liquid_core::list_source(&private.workspace.source_root(&source).unwrap(), "").unwrap();
    let names: Vec<(&str, bool)> = entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.folder))
        .collect();
    assert_eq!(
        names,
        [
            ("drafts", true),
            ("packing-list.md", false),
            ("schema.sql", false)
        ]
    );
    let inner =
        liquid_core::list_source(&private.workspace.source_root(&source).unwrap(), "drafts")
            .unwrap();
    assert_eq!(inner[0].name, "idea.txt");

    assert_eq!(
        private.file(&source, "packing-list.md"),
        Shown::Text("# Packing list\n\n- Passport\n".into())
    );
    assert_eq!(private.file(&source, "schema.sql"), Shown::Other);
    for outside in ["../secret.txt", "drafts/../../secret.txt", "/etc/hosts"] {
        assert_eq!(
            private.workspace.source_file(&source, outside).unwrap_err(),
            Error::NotFound,
            "{outside}"
        );
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(folder.0.join("secret.txt"), folder.0.join("docs/link.txt"))
            .unwrap();
        assert_eq!(
            private
                .workspace
                .source_file(&source, "link.txt")
                .unwrap_err(),
            Error::NotFound
        );
    }
}

#[test]
fn a_file_past_50_mib_is_refused_and_a_moved_file_is_located_again() {
    let folder = Folder::new("large");
    let path = folder.write("big.txt", "");
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(liquid_core::MAX_SOURCE_FILE + 1)
        .unwrap();
    let mut private = Private::new();
    let source = private.add(&path);
    assert_eq!(
        private.workspace.source_file(&source, "").unwrap_err(),
        Error::TooLarge
    );

    let moved = folder.write("moved.txt", "here");
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        private.workspace.source_file(&source, "").unwrap_err(),
        Error::NotFound
    );
    private
        .workspace
        .locate_source(&owner(), &source, moved.to_str().unwrap())
        .unwrap();
    assert_eq!(private.file(&source, ""), Shown::Text("here".into()));
}

#[test]
fn a_single_column_csv_keeps_quoted_empty_rows_and_skips_blank_lines() {
    let folder = Folder::new("quoted-empty");
    let path = folder.write("names.csv", "Name\n\"\"\n\nBob\n\"\"");
    let mut private = Private::new();
    let source = private.add(&path);
    let table = private.table(&source);
    assert_eq!(table.rows, [[""], ["Bob"], [""]]);
}

#[test]
fn a_csv_with_more_columns_than_a_table_holds_is_refused() {
    let folder = Folder::new("wide");
    let header: Vec<String> = (0..=MAX_FIELDS).map(|at| format!("c{at}")).collect();
    let path = folder.write("wide.csv", format!("{}\n1\n", header.join(",")));
    let mut private = Private::new();
    let source = private.add(&path);
    assert_eq!(
        private.workspace.source_file(&source, "").unwrap_err(),
        Error::TooLarge
    );
}

#[cfg(unix)]
#[test]
fn a_named_pipe_named_like_a_csv_is_refused_without_waiting_for_a_writer() {
    let folder = Folder::new("pipe");
    let path = folder.0.join("x.csv");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let (sent, received) = std::sync::mpsc::channel();
    let root = folder.0.clone();
    std::thread::spawn(move || {
        let _ = sent.send(liquid_core::read_source(&root, "x.csv"));
    });
    let read = received
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the pipe was opened and waited for a writer");
    assert_eq!(read.unwrap_err(), Error::WrongKind);
}
