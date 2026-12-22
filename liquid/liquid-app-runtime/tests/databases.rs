use liquid_app_runtime::{
    AppErrorKind, Confinement, DatabaseContents, DatabaseReader, MAX_DATABASE_BYTES,
};
use rusqlite::Connection;
use std::{io::ErrorKind, path::Path, path::PathBuf, process::Command, time::Instant};

const WORKER: &str = env!("CARGO_BIN_EXE_liquid-app-worker");
const UNREADABLE: &str = "Could not preview this file.";

fn confinement() -> Confinement {
    if cfg!(target_os = "macos") {
        Confinement::Seatbelt
    } else {
        Confinement::UnconfinedForTests
    }
}

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn folder(name: &str) -> Folder {
    let id = std::process::id();
    let free = (0..1000)
        .map(|at| std::env::temp_dir().join(format!("liquid-db-{name}-{id}-{at}")))
        .find(|folder| match std::fs::create_dir(folder) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => false,
            made => made.map(|()| true).expect("the folder is made"),
        });
    Folder(free.expect("a folder of its own"))
}

fn database(name: &str, sql: &str) -> Vec<u8> {
    let folder = folder(name);
    let file = folder.0.join("made.sqlite");
    Connection::open(&file)
        .and_then(|made| made.execute_batch(sql))
        .expect("the database is made");
    std::fs::read(file).expect("the database is read")
}

fn open(file: &[u8]) -> Result<(DatabaseReader, DatabaseContents), String> {
    DatabaseReader::open(Path::new(WORKER), confinement(), file)
        .map_err(|error| error.message().to_owned())
}

fn listed(contents: &DatabaseContents) -> Vec<(&str, u64)> {
    let tables = contents.tables.iter();
    tables
        .map(|table| (table.name.as_str(), table.rows))
        .collect()
}

#[test]
fn a_database_is_read_table_by_table_and_page_by_page() {
    let file = database(
        "pages",
        r#"CREATE TABLE "odd ""name""; --" (id INTEGER PRIMARY KEY, "a ""b""" TEXT);
        CREATE TABLE People (id INTEGER PRIMARY KEY, name TEXT, height REAL, photo BLOB, note,
            loud TEXT GENERATED ALWAYS AS (upper(name)) VIRTUAL);
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 120)
        INSERT INTO People (id, name, height, photo) SELECT i, 'P' || i, i / 2.0, zeroblob(i) FROM n;
        INSERT INTO "odd ""name""; --" VALUES (7, 'x');"#,
    );
    let (mut reader, contents) = open(&file).unwrap();
    assert_eq!(
        listed(&contents),
        [("People", 120), ("odd \"name\"; --", 1)]
    );
    assert!(!contents.separate_log);
    let first = reader.page(0, 0).unwrap();
    assert_eq!(
        first.columns,
        ["id", "name", "height", "photo", "note", "loud"]
    );
    assert_eq!(first.rows.len(), 50);
    assert_eq!(
        first.rows[0],
        ["1", "P1", "0.5", "[blob: 1 byte]", "NULL", "P1"]
    );
    let last = reader.page(0, 2).unwrap();
    assert_eq!(last.rows.len(), 20);
    assert_eq!(last.rows[19][3], "[blob: 120 bytes]");
    assert!(reader.page(0, 3).unwrap().rows.is_empty());
    let odd = reader.page(1, 0).unwrap();
    assert_eq!(
        (odd.columns, odd.rows),
        (
            vec!["id".into(), "a \"b\"".into()],
            vec![vec!["7".into(), "x".into()]]
        )
    );
    for (table, page) in [(2, 0), (0, u64::MAX), (0, i64::MAX as u64 / 50 + 1)] {
        let missing = reader.page(table, page).unwrap_err();
        assert_eq!(missing.message(), "This table is unavailable.");
    }
    assert_eq!(reader.page(0, 0).unwrap(), first);
}

#[test]
fn wide_rows_and_long_cells_are_cut() {
    let columns = (0..60).map(|at| format!("c{at}")).collect::<Vec<_>>();
    let file = database(
        "wide",
        &format!(
            "CREATE TABLE Wide ({});
             INSERT INTO Wide (c0, c59) VALUES (printf('%.*c', 3000000, 'ä'), 'end');",
            columns.join(",")
        ),
    );
    let page = open(&file).unwrap().0.page(0, 0).unwrap();
    assert_eq!((page.columns.len(), page.rows[0].len()), (50, 50));
    assert_eq!(page.rows[0][0].chars().count(), 1024);
}

#[test]
fn many_long_cells_of_one_row_are_cut_before_they_fill_the_memory() {
    let columns = (0..12).map(|at| {
        format!(
            "t{at} GENERATED ALWAYS AS (char(0, 228, 128512) || printf('%.*c', size, 'x')) VIRTUAL"
        )
    });
    let sql = format!(
        "PRAGMA encoding = 'UTF-16le'; CREATE TABLE Big (size, {});
         INSERT INTO Big VALUES (12000000);",
        columns.collect::<Vec<_>>().join(",")
    );
    let page = open(&database("long", &sql)).unwrap().0.page(0, 0).unwrap();
    let cut = format!("␀ä😀{}", "x".repeat(1021));
    assert_eq!(
        page.rows,
        [[vec!["12000000".to_owned()], vec![cut; 12]].concat()]
    );
}

#[test]
fn text_with_zero_characters_is_shown_whole_in_every_encoding() {
    for encoding in ["UTF-8", "UTF-16le", "UTF-16be"] {
        let file = database(
            "zero",
            &format!(
                "PRAGMA encoding = '{encoding}'; CREATE TABLE Odd (a, b TEXT);
                 INSERT INTO Odd VALUES ('left' || char(0) || 'right', char(0, 228, 0));"
            ),
        );
        let page = open(&file).unwrap().0.page(0, 0).unwrap();
        assert_eq!(page.rows, [["left␀right", "␀ä␀"]], "{encoding}");
    }
}

#[test]
fn a_file_of_a_later_format_is_refused_like_sqlite_refuses_it() {
    let mut file = database("format", "CREATE TABLE Plain (a);");
    for (written, read, opens) in [(1, 1, true), (2, 2, true), (1, 3, false), (255, 255, false)] {
        file[18..20].copy_from_slice(&[written, read]);
        let opened = open(&file).map(|(_, contents)| contents.separate_log);
        let wanted = opens.then_some(read == 2).ok_or(UNREADABLE.to_owned());
        assert_eq!(opened, wanted, "{written} {read}");
    }
}

#[test]
fn only_stored_tables_are_listed_and_nothing_in_the_file_runs() {
    let mut file = database(
        "hostile",
        "CREATE TABLE Plain (a, b DEFAULT (load_extension('/tmp/x')));
         INSERT INTO Plain (a, b) VALUES (1, 2);
         CREATE VIEW Endless AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i FROM n)
             SELECT count(*) FROM n;
         CREATE TRIGGER Hook AFTER INSERT ON Plain BEGIN DELETE FROM Plain; END;
         CREATE VIRTUAL TABLE Words USING fts5(text);
         INSERT INTO Words VALUES ('hello');
         CREATE TABLE Disguise_ (x);",
    );
    let (from, to) = (b"CREATE TABLE Disguise_ (x)", b"CREATE VIEW Disguise AS X ");
    let at = file.windows(from.len()).position(|part| part == from);
    let (_, contents) = open(&file).unwrap();
    let names = listed(&contents);
    assert!(names.contains(&("Plain", 1)) && names.contains(&("Disguise_", 0)));
    assert!(
        !names
            .iter()
            .any(|(name, _)| ["Endless", "Words"].contains(name))
    );
    file[at.unwrap()..][..from.len()].copy_from_slice(to);
    if let Ok((_, contents)) = open(&file) {
        assert!(
            !listed(&contents)
                .iter()
                .any(|(name, _)| name.starts_with("Disguise"))
        );
    }
}

#[test]
fn a_cell_that_computes_more_than_a_preview_may_hold_is_refused() {
    let file = database(
        "computed",
        "CREATE TABLE Big (a, huge GENERATED ALWAYS AS (length(hex(zeroblob(a)))) VIRTUAL);
         INSERT INTO Big (a) VALUES (40000000);",
    );
    let mut reader = open(&file).unwrap().0;
    let refused = reader.page(0, 0).unwrap_err();
    assert_eq!(refused.message(), UNREADABLE);
}

#[test]
fn a_file_with_a_separate_log_is_read_as_it_stands_and_says_so() {
    let folder = folder("log");
    let path = folder.0.join("live.sqlite");
    let live = Connection::open(&path).unwrap();
    live.execute_batch(
        "PRAGMA journal_mode = WAL; CREATE TABLE Notes (a); INSERT INTO Notes VALUES (1);
         PRAGMA wal_checkpoint(TRUNCATE); INSERT INTO Notes VALUES (2);",
    )
    .unwrap();
    let (_, contents) = open(&std::fs::read(&path).unwrap()).unwrap();
    assert!(contents.separate_log);
    assert_eq!(listed(&contents), [("Notes", 1)]);
}

#[test]
fn what_is_no_database_or_too_large_is_refused() {
    let tables = |count: usize| {
        let sql = (0..count).map(|at| format!("CREATE TABLE T{at} (a);"));
        database(&format!("many-{count}"), &sql.collect::<String>())
    };
    assert_eq!(open(&tables(100)).unwrap().1.tables.len(), 100);
    assert!(open(b"").unwrap().1.tables.is_empty());
    for (file, message) in [
        (tables(101), "Database previews are limited to 100 tables."),
        (b"PK\x03\x04 not a database".to_vec(), UNREADABLE),
        (b"SQLite format 3\0".to_vec(), UNREADABLE),
        (
            vec![0; MAX_DATABASE_BYTES + 1],
            "This file is too large to preview.",
        ),
    ] {
        assert_eq!(open(&file).err().as_deref(), Some(message));
    }
}

#[test]
fn a_damaged_file_never_does_more_than_fail() {
    let sound = database(
        "damaged",
        "CREATE TABLE A (id INTEGER PRIMARY KEY, t TEXT, b BLOB) ; CREATE INDEX I ON A (t);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 400)
         INSERT INTO A SELECT i, printf('%.*c', i * 3, 'x'), zeroblob(i) FROM n;",
    );
    let mut state = 0x9e37_79b9_u32;
    let mut random = |below: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % below
    };
    let started = Instant::now();
    for round in 0..60 {
        let mut file = sound.clone();
        let reach = if round % 2 == 0 { 4096 } else { file.len() };
        for _ in 0..1 + random(24) {
            file[16 + random(reach - 16)] = random(256) as u8;
        }
        if round % 5 == 0 {
            file.truncate(random(sound.len()));
        }
        let Ok((mut reader, contents)) = open(&file) else {
            continue;
        };
        for table in 0..contents.tables.len() {
            for page in 0..3 {
                if let Err(error) = reader.page(table, page) {
                    assert_ne!(error.kind(), AppErrorKind::Limit, "{error}");
                }
            }
        }
    }
    assert!(started.elapsed().as_secs() < 60);
}

#[test]
fn a_reader_that_cannot_start_is_refused_and_the_worker_still_needs_its_confinement() {
    let here = std::env::current_dir().unwrap();
    let shared = here.ancestors().find_map(|above| {
        let below = Path::new(WORKER).strip_prefix(above).ok()?;
        let up = here.strip_prefix(above).ok()?.components().map(|_| "..");
        Some(up.collect::<PathBuf>().join(below))
    });
    if let Some(relative) = shared {
        assert!(relative.is_relative() && relative.is_file());
        assert!(DatabaseReader::open(&relative, confinement(), b"").is_ok());
    }
    let missing = Path::new("/nonexistent/worker");
    assert!(DatabaseReader::open(missing, confinement(), b"").is_err());
    let status = Command::new(WORKER).arg("--database").status().unwrap();
    assert_eq!(status.code(), Some(2));
}
