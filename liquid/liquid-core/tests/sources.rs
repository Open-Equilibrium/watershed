#![allow(clippy::unwrap_used)]

mod common;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use common::*;
use liquid_core::{
    Actor, Applied, AreaId, BlockId, BlockKind, Chart, ChartKind, ChartPoint, ChartSetup,
    ChartSource, ChartValue, Created, Document, EntryQuery, Error, Failure, Found, LineSetup,
    LineStyle, MAX_FIELDS, MAX_SOURCE_CELLS, Mutation, PageId, PersonId, Place, Purge, Shown,
    SourceId, SourceKind, SourceTable, Store, Value,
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

    fn new_chart(&mut self) -> BlockId {
        block(
            &mut self.workspace,
            Mutation::AddChartBlock {
                page: self.page.clone(),
                after: None,
            },
        )
        .0
    }

    fn set_chart(&mut self, block: &BlockId, setup: ChartSetup) -> Result<Applied, Error> {
        self.edit(Mutation::SetChart {
            page: self.page.clone(),
            block: block.clone(),
            setup,
        })
    }

    fn chart(&mut self, block: &BlockId) -> Chart {
        self.workspace.chart(&self.page, block).unwrap().unwrap()
    }

    fn new_calculation(&mut self) -> BlockId {
        block(
            &mut self.workspace,
            Mutation::AddCalculationBlock {
                page: self.page.clone(),
                after: None,
            },
        )
        .0
    }

    fn formula(&mut self, block: &BlockId, formula: &str) -> Value {
        let calculation = self
            .workspace
            .calculation(&self.page, block)
            .unwrap()
            .unwrap();
        let line = calculation.lines[0].id.clone();
        self.edit(Mutation::SetLine {
            page: self.page.clone(),
            block: block.clone(),
            line,
            setup: LineSetup {
                label: "Spent".into(),
                formula: formula.into(),
                style: LineStyle::Plain,
            },
        })
        .unwrap();
        self.value(block)
    }

    fn value(&mut self, block: &BlockId) -> Value {
        let calculation = self
            .workspace
            .calculation(&self.page, block)
            .unwrap()
            .unwrap();
        calculation.lines[0].value.clone()
    }
}

const BANK: &str = "Date,Text,Amount\n\
2026-11-01,REWE SAGT DANKE,-84.20\n\
2026-10-30,STADTWERKE,-96.00\n\
2026-10-24,GEHALT,\"+3,200.00\"\n\
2026-10-30,KINO,-11.80\n";

fn assert_points(got: &[ChartPoint], want: &[(&str, f64)]) {
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (point, (label, value)) in got.iter().zip(want) {
        assert_eq!(point.label, *label);
        assert!((point.value - value).abs() < 1e-9, "{point:?}");
    }
}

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
fn a_source_s_name_is_kept_in_its_own_document_and_not_in_its_area() {
    let folder = Folder::new("own-document");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let source = private.add(&path);
    private
        .edit(Mutation::RenameSource {
            source: source.clone(),
            name: "Bank statement".into(),
        })
        .unwrap();
    let area = Document::Area(private.area.clone());
    let (in_area, workspace) = replica(private.workspace, std::slice::from_ref(&area));
    let (in_source, _) = replica(workspace, &[Document::Source(source)]);
    assert!(!contains(&in_area, "bank-export.csv"));
    assert!(!contains(&in_area, "Bank statement"));
    assert!(contains(&in_source, "Bank statement"));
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
        (&listed[0].id, listed[0].name.as_str(), listed[0].kind),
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
fn a_version_preview_lists_the_sources_of_its_area() {
    let folder = Folder::new("preview");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let area = private.area.clone();
    let page = private.page.clone();
    let source = private.add(&path);
    private
        .edit(Mutation::AddSection {
            page: page.clone(),
            after: None,
            text: "October".into(),
        })
        .unwrap();
    let versions = private.workspace.versions(&page).unwrap();
    let mut preview = private
        .workspace
        .preview(&page, &versions[0].after)
        .unwrap();
    let listed = preview.sources(&area).unwrap();
    assert_eq!(
        (listed[0].id.clone(), listed[0].name.as_str()),
        (source, "bank-export.csv")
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
    let added = private
        .workspace
        .add_source(&owner(), &area, Some(&page), path.to_str().unwrap())
        .unwrap();
    let Some(Created::Source(source)) = added.created else {
        panic!("a Source")
    };
    private
        .edit(Mutation::DeletePage { page: page.clone() })
        .unwrap();
    assert!(private.workspace.source_path(&source).unwrap().is_some());

    private
        .workspace
        .purge(&owner(), &Purge::Page(page.clone()))
        .unwrap();

    assert_eq!(private.workspace.source_path(&source).unwrap(), None);
    let (bytes, _) = replica(private.workspace, &[Document::Source(source)]);
    assert!(bytes.is_empty());
}

#[test]
fn renaming_and_removing_a_source_are_reverted_from_history() {
    let folder = Folder::new("history");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let source = private.add(&path);
    private
        .edit(Mutation::RenameSource {
            source: source.clone(),
            name: "Bank".into(),
        })
        .unwrap();
    let removed = private
        .edit(Mutation::RemoveSource {
            source: source.clone(),
        })
        .unwrap();
    assert!(private.workspace.sources(&private.area).unwrap().is_empty());
    let entries = private
        .workspace
        .entries(&EntryQuery {
            page: None,
            actor: None,
            origin: None,
            before: None,
            block: None,
            limit: 10,
        })
        .unwrap()
        .entries;
    assert_eq!(entries[0].title, "Removed the Source “Bank”");
    private
        .workspace
        .revert(&owner(), &[removed.action])
        .unwrap();
    let listed = private.workspace.sources(&private.area).unwrap();
    assert_eq!(listed[0].name, "Bank");
    assert!(private.workspace.source_file(&source, "").is_ok());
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

    let entries = private.workspace.source_entries(&source, "").unwrap();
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
    let inner = private.workspace.source_entries(&source, "drafts").unwrap();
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
fn an_image_or_pdf_source_comes_with_the_bytes_read_for_it() {
    let folder = Folder::new("media");
    folder.write("docs/receipt.png", "png bytes");
    folder.write("docs/offer.pdf", "pdf bytes");
    let mut private = Private::new();
    let source = private.add(&folder.0.join("docs"));
    assert_eq!(
        private.file(&source, "receipt.png"),
        Shown::Image(b"png bytes".to_vec())
    );
    assert_eq!(
        private.file(&source, "offer.pdf"),
        Shown::Pdf(b"pdf bytes".to_vec())
    );
    let huge = folder.write("docs/huge.pdf", "");
    std::fs::File::options()
        .write(true)
        .open(&huge)
        .unwrap()
        .set_len(liquid_core::MAX_SOURCE_FILE + 1)
        .unwrap();
    assert_eq!(
        private
            .workspace
            .source_file(&source, "huge.pdf")
            .unwrap_err(),
        Error::TooLarge
    );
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
fn a_chart_draws_a_csv_source_and_follows_its_file() {
    let folder = Folder::new("chart");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let source = private.add(&path);
    let table = private.table(&source);
    let (date, amount) = (table.columns[0].id.clone(), table.columns[2].id.clone());
    let block = private.new_chart();
    private
        .set_chart(
            &block,
            ChartSetup {
                kind: ChartKind::Line,
                source: Some(ChartSource::Source(source.clone())),
                group: Some(date),
                value: ChartValue::Sum(amount),
            },
        )
        .unwrap();
    let chart = private.chart(&block);
    assert_eq!(chart.source_name.as_deref(), Some("bank-export.csv"));
    assert_points(
        &chart.points,
        &[
            ("2026-10-24", 3200.0),
            ("2026-10-30", -107.8),
            ("2026-11-01", -84.2),
        ],
    );
    let users = private.workspace.source_users(&source).unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!((&users[0].page, &users[0].block), (&private.page, &block));

    std::fs::write(&path, "Date,Text,Amount\n2026-11-02,MIETE,-950\n").unwrap();
    assert_points(&private.chart(&block).points, &[("2026-11-02", -950.0)]);

    let bar = ChartSetup {
        kind: ChartKind::Bar,
        source: Some(ChartSource::Source(source.clone())),
        group: None,
        value: ChartValue::Sum(table.columns[1].id.clone()),
    };
    assert_eq!(
        private.set_chart(&block, bar).unwrap_err(),
        Error::WrongKind
    );
    assert!(matches!(private.file(&source, ""), Shown::Table(_)));
}

#[test]
fn a_semicolon_csv_reads_commas_as_decimal_marks() {
    let folder = Folder::new("semicolon");
    let path = folder.write(
        "konto.csv",
        "Datum;Text;Betrag\n2026-11-01;REWE;-84,20\n2026-10-24;GEHALT;3.200,00\n",
    );
    let mut private = Private::new();
    let source = private.add(&path);
    let table = private.table(&source);
    assert!(table.columns[2].number);
    let block = private.new_chart();
    private
        .set_chart(
            &block,
            ChartSetup {
                kind: ChartKind::Bar,
                source: Some(ChartSource::Source(source)),
                group: None,
                value: ChartValue::Sum(table.columns[2].id.clone()),
            },
        )
        .unwrap();
    let chart = private.chart(&block);
    assert!(
        (chart.points[0].value - 3115.8).abs() < 1e-9,
        "{:?}",
        chart.points
    );
}

#[test]
fn a_semicolon_csv_with_commas_inside_a_quoted_header_keeps_its_columns() {
    let folder = Folder::new("quoted-separator");
    let path = folder.write(
        "names.csv",
        "\"Last, First, Middle\";Amount\n\"Smith, John, A\";10\n",
    );
    let mut private = Private::new();
    let source = private.add(&path);
    let table = private.table(&source);
    assert_eq!(
        table
            .columns
            .iter()
            .map(|column| column.name.as_str())
            .collect::<Vec<_>>(),
        ["Last, First, Middle", "Amount"]
    );
    assert_eq!(table.rows, [["Smith, John, A", "10"]]);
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

#[test]
fn a_small_csv_that_would_pad_to_too_many_cells_is_refused() {
    let folder = Folder::new("padded");
    let header: Vec<String> = (0..MAX_FIELDS).map(|at| format!("c{at}")).collect();
    let rows = "1\n".repeat(MAX_SOURCE_CELLS / MAX_FIELDS + 1);
    let path = folder.write("padded.csv", format!("{}\n{rows}", header.join(",")));
    let mut private = Private::new();
    let source = private.add(&path);
    assert_eq!(
        private.workspace.source_file(&source, "").unwrap_err(),
        Error::TooLarge
    );
}

#[test]
fn repeated_column_names_each_keep_an_id_of_their_own() {
    let folder = Folder::new("repeated");
    let path = folder.write("repeat.csv", "a,a,a#2,a,a\n1,2,3,4,5\n");
    let mut private = Private::new();
    let source = private.add(&path);
    let table = private.table(&source);
    let ids: HashSet<_> = table.columns.iter().map(|column| &column.id).collect();
    assert_eq!(ids.len(), 5);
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

#[test]
fn a_chart_picks_the_second_of_two_columns_with_the_same_header() {
    let folder = Folder::new("duplicate-headers");
    let path = folder.write("double.csv", "Amount,Amount\n1,2\n3,4\n");
    let mut private = Private::new();
    let source = private.add(&path);
    let table = private.table(&source);
    assert_ne!(table.columns[0].id, table.columns[1].id);
    let block = private.new_chart();
    private
        .set_chart(
            &block,
            ChartSetup {
                kind: ChartKind::Bar,
                source: Some(ChartSource::Source(source)),
                group: None,
                value: ChartValue::Sum(table.columns[1].id.clone()),
            },
        )
        .unwrap();
    assert_eq!(private.chart(&block).points[0].value, 6.0);
}

#[test]
fn a_formula_reads_a_csv_source_column_and_follows_its_file() {
    let folder = Folder::new("formula");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let source = private.add(&path);
    let amount = private.table(&source).columns[2].id.clone();
    let report = private.new_calculation();
    let value = private.formula(&report, &format!("SUM({{{source}.{amount}}})"));
    assert_eq!(value.to_string(), "3008");
    let calculation = private
        .workspace
        .calculation(&private.page, &report)
        .unwrap()
        .unwrap();
    assert_eq!(
        calculation.lines[0].references,
        [Some("bank-export.csv.Amount".to_string())]
    );

    std::fs::write(&path, "Date,Text,Amount\n2026-11-02,MIETE,-950\n").unwrap();
    assert_eq!(private.value(&report), Value::Number(-950.0));

    private
        .edit(Mutation::RemoveSource {
            source: source.clone(),
        })
        .unwrap();
    assert_eq!(private.value(&report), Value::Error(Failure::Ref));
}

fn utf16(text: &str, bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
    text.encode_utf16().flat_map(bytes).collect()
}

#[test]
fn a_source_in_another_encoding_reads_as_its_text() {
    let folder = Folder::new("encodings");
    let text = "Name,Amount\nCafé,10\n";
    let little = [&[0xFF, 0xFE][..], &utf16(text, u16::to_le_bytes)].concat();
    let big = [&[0xFE, 0xFF][..], &utf16(text, u16::to_be_bytes)].concat();
    let bom = [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat();
    let windows = b"Name,Amount\nCaf\xE9,10\n".to_vec();
    let mut private = Private::new();
    for (name, bytes) in [
        ("utf16-le.csv", little),
        ("utf16-be.csv", big),
        ("utf8-bom.csv", bom),
        ("windows-1252.csv", windows),
    ] {
        let path = folder.write(name, bytes);
        let source = private.add(&path);
        let table = private.table(&source);
        assert_eq!(table.columns[0].name, "Name", "{name}");
        assert_eq!(table.rows, [["Café", "10"]], "{name}");
    }

    let notes = folder.write("notes.md", b"\xEF\xBB\xBF# Caf\xC3\xA9\n");
    let source = private.add(&notes);
    assert_eq!(private.file(&source, ""), Shown::Text("# Café\n".into()));
    let latin = folder.write("latin.md", b"# Caf\xE9\n");
    let source = private.add(&latin);
    assert_eq!(private.file(&source, ""), Shown::Text("# Café\n".into()));
}

fn names_under(private: &mut Private, parent: Option<&PageId>) -> Vec<String> {
    private
        .workspace
        .sources(&private.area)
        .unwrap()
        .into_iter()
        .filter(|source| source.parent.as_ref() == parent)
        .map(|source| source.name)
        .collect()
}

#[test]
fn a_source_moves_under_a_page_and_among_its_siblings_and_back() {
    let folder = Folder::new("move");
    let bank = folder.write("bank.csv", BANK);
    let notes = folder.write("notes.md", "# Notes");
    let trip = folder.write("trip.txt", "Lisbon");
    let mut private = Private::new();
    let bank_source = private.add(&bank);
    let notes_source = private.add(&notes);
    let trip_source = private.add(&trip);
    let page = private.page.clone();

    let moved = private
        .edit(Mutation::MoveSource {
            source: trip_source.clone(),
            parent: Some(page.clone()),
            place: Place::Last,
        })
        .unwrap();
    assert_eq!(names_under(&mut private, Some(&page)), ["trip.txt"]);
    assert_eq!(names_under(&mut private, None), ["bank.csv", "notes.md"]);
    let entries = private
        .workspace
        .entries(&EntryQuery {
            page: None,
            actor: None,
            origin: None,
            before: None,
            block: None,
            limit: 1,
        })
        .unwrap()
        .entries;
    assert_eq!(entries[0].title, "Moved the Source “trip.txt”");

    private
        .edit(Mutation::MoveSource {
            source: bank_source.clone(),
            parent: None,
            place: Place::After(notes_source.clone()),
        })
        .unwrap();
    assert_eq!(names_under(&mut private, None), ["notes.md", "bank.csv"]);

    assert_eq!(
        private
            .edit(Mutation::MoveSource {
                source: notes_source.clone(),
                parent: Some(PageId::parse(&"0".repeat(32)).unwrap()),
                place: Place::Last,
            })
            .unwrap_err(),
        Error::NotFound
    );
    assert_eq!(
        private
            .edit(Mutation::MoveSource {
                source: bank_source.clone(),
                parent: None,
                place: Place::After(trip_source.clone()),
            })
            .unwrap_err(),
        Error::NotFound
    );

    private.workspace.revert(&owner(), &[moved.action]).unwrap();
    assert_eq!(names_under(&mut private, Some(&page)), Vec::<String>::new());
    let mut root = names_under(&mut private, None);
    root.sort();
    assert_eq!(root, ["bank.csv", "notes.md", "trip.txt"]);
}

#[test]
fn removing_a_chart_takes_its_source_user_and_undo_brings_it_back() {
    let folder = Folder::new("removed-chart");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let source = private.add(&path);
    let table = private.table(&source);
    let block = private.new_chart();
    private
        .set_chart(
            &block,
            ChartSetup {
                kind: ChartKind::Bar,
                source: Some(ChartSource::Source(source.clone())),
                group: Some(table.columns[0].id.clone()),
                value: ChartValue::Count,
            },
        )
        .unwrap();
    assert_eq!(private.workspace.source_users(&source).unwrap().len(), 1);

    let page = private.page.clone();
    let view = private
        .workspace
        .views(&page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .find(|view| view.block == block)
        .unwrap()
        .id;
    private.edit(Mutation::RemoveView { page, view }).unwrap();
    assert!(private.workspace.source_users(&source).unwrap().is_empty());

    private.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(private.workspace.source_users(&source).unwrap().len(), 1);
}

#[test]
fn a_copied_page_s_chart_is_listed_as_a_user_of_its_source() {
    let folder = Folder::new("copied-source-chart");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let source = private.add(&path);
    let table = private.table(&source);
    let block = private.new_chart();
    private
        .set_chart(
            &block,
            ChartSetup {
                kind: ChartKind::Bar,
                source: Some(ChartSource::Source(source.clone())),
                group: Some(table.columns[0].id.clone()),
                value: ChartValue::Count,
            },
        )
        .unwrap();
    let page = private.page.clone();
    let Some(Created::Page(copy)) = private
        .edit(Mutation::DuplicatePage {
            page,
            template: false,
        })
        .unwrap()
        .created
    else {
        panic!("a Page")
    };
    let copied = private
        .workspace
        .views(&copy, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .find(|view| view.kind == BlockKind::Chart)
        .unwrap()
        .block;
    let users = private.workspace.source_users(&source).unwrap();
    assert!(
        users
            .iter()
            .any(|user| user.page == copy && user.block == copied)
    );
}

#[test]
fn restoring_a_removed_chart_lists_it_as_a_user_of_its_source_again() {
    let folder = Folder::new("restored-source-chart");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let source = private.add(&path);
    let table = private.table(&source);
    let block = private.new_chart();
    let set = private
        .set_chart(
            &block,
            ChartSetup {
                kind: ChartKind::Bar,
                source: Some(ChartSource::Source(source.clone())),
                group: Some(table.columns[0].id.clone()),
                value: ChartValue::Count,
            },
        )
        .unwrap()
        .action;
    let page = private.page.clone();
    let view = private
        .workspace
        .views(&page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .find(|view| view.block == block)
        .unwrap()
        .id;
    private
        .edit(Mutation::RemoveView {
            page: page.clone(),
            view,
        })
        .unwrap();
    assert!(private.workspace.source_users(&source).unwrap().is_empty());

    private.workspace.restore(&owner(), &page, &set).unwrap();
    assert_eq!(private.workspace.source_users(&source).unwrap().len(), 1);
}

#[test]
fn a_deleted_page_s_sources_leave_search_until_undo_and_for_good_after_purge() {
    let folder = Folder::new("deleted-page-search");
    let path = folder.write("bank-export.csv", BANK);
    let mut private = Private::new();
    let area = private.area.clone();
    let page = private.page.clone();
    private
        .workspace
        .add_source(&owner(), &area, Some(&page), path.to_str().unwrap())
        .unwrap();
    let found = |private: &mut Private| {
        private
            .workspace
            .search("bank", Found::Source, 10)
            .unwrap()
            .len()
    };
    assert_eq!(found(&mut private), 1);

    private
        .edit(Mutation::DeletePage { page: page.clone() })
        .unwrap();
    assert_eq!(found(&mut private), 0);
    private.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(found(&mut private), 1);
    private.workspace.redo(&owner()).unwrap().unwrap();
    assert_eq!(found(&mut private), 0);

    private
        .workspace
        .purge(&owner(), &Purge::Page(page))
        .unwrap();
    assert_eq!(found(&mut private), 0);
}
