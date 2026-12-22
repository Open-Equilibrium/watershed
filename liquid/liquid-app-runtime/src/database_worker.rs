use crate::{
    AppError, MAX_DATABASE_ANSWER_BYTES, MAX_DATABASE_BYTES, MAX_WORKER_REQUEST_BYTES,
    database::{DatabaseContents, DatabaseRows, DatabaseTable, PageRequest, Refusal},
    error::worker,
    protocol::{frame, read_frame},
};
use rusqlite::{
    Connection, MAIN_DB,
    config::DbConfig,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
    types::ValueRef,
};
use serde::Serialize;
use std::io::{Read, Write};

const MAX_TABLES: usize = 100;
const MAX_COLUMNS: usize = 50;
const MAX_CELL_CHARS: usize = 1024;
const PAGE_ROWS: u64 = 50;
const HEAP_BYTES: usize = 256 * 1024 * 1024;
const HEADER_BYTES: usize = 100;
const MAGIC: &[u8] = b"SQLite format 3\0";
const FORMAT_VERSIONS: std::ops::RangeInclusive<usize> = 18..=19;
const LOGGED: u8 = 2;
const ROLLBACK: u8 = 1;
const HIDDEN_IN_VIRTUAL_TABLE: i64 = 1;

pub(crate) fn serve(input: &mut impl Read, output: &mut impl Write) -> Result<(), AppError> {
    let Some(file) = read_frame(input, MAX_DATABASE_BYTES)? else {
        return Ok(());
    };
    let database = match Database::open(file) {
        Ok((database, contents)) => {
            send(output, &Ok(contents))?;
            database
        }
        Err(refusal) => return send::<DatabaseContents>(output, &Err(refusal)),
    };
    while let Some(request) = read_frame(input, MAX_WORKER_REQUEST_BYTES)? {
        let request = serde_json::from_slice(&request)
            .map_err(|error| worker(format!("malformed request: {error}")))?;
        send(output, &database.page(request))?;
    }
    Ok(())
}

fn send<T: Serialize>(
    output: &mut impl Write,
    answer: &Result<T, Refusal>,
) -> Result<(), AppError> {
    let failed = |error| worker(format!("the database channel failed: {error}"));
    output
        .write_all(&frame(answer, MAX_DATABASE_ANSWER_BYTES)?)
        .map_err(failed)?;
    output.flush().map_err(failed)
}

struct Database {
    connection: Connection,
    tables: Vec<String>,
}

impl From<rusqlite::Error> for Refusal {
    fn from(_: rusqlite::Error) -> Self {
        Self::Unreadable
    }
}

impl Database {
    fn open(mut file: Vec<u8>) -> Result<(Self, DatabaseContents), Refusal> {
        let mut connection = Connection::open_in_memory()?;
        let mut separate_log = false;
        if !file.is_empty() {
            if file.len() < HEADER_BYTES || !file.starts_with(MAGIC) {
                return Err(Refusal::Unreadable);
            }
            for version in &mut file[FORMAT_VERSIONS] {
                if *version == LOGGED {
                    separate_log = true;
                    *version = ROLLBACK;
                }
            }
            connection.query_row(
                &format!("PRAGMA hard_heap_limit = {HEAP_BYTES}"),
                [],
                |_| Ok(()),
            )?;
            connection.deserialize_read_exact(MAIN_DB, &file[..], file.len(), true)?;
            drop(file);
        }
        confine(&mut connection)?;
        let tables = tables(&connection)?;
        let mut listed = Vec::with_capacity(tables.len());
        for name in &tables {
            let count = format!("SELECT count(*) FROM main.{}", quoted(name));
            let rows: i64 = connection.query_row(&count, [], |row| row.get(0))?;
            listed.push(DatabaseTable {
                name: name.chars().take(MAX_CELL_CHARS).collect(),
                rows: rows.unsigned_abs(),
            });
        }
        let contents = DatabaseContents {
            tables: listed,
            separate_log,
        };
        Ok((Self { connection, tables }, contents))
    }

    fn page(&self, PageRequest { table, page }: PageRequest) -> Result<DatabaseRows, Refusal> {
        let table = self.tables.get(table).ok_or(Refusal::NoSuchTable)?;
        let offset = page
            .checked_mul(PAGE_ROWS)
            .and_then(|offset| i64::try_from(offset).ok())
            .ok_or(Refusal::NoSuchTable)?;
        let mut listing = self
            .connection
            .prepare(&format!("PRAGMA main.table_xinfo({})", quoted(table)))?;
        let columns = listing
            .query_map([], |row| Ok((row.get::<_, String>(1)?, row.get(6)?)))?
            .filter(|column| !matches!(column, Ok((_, HIDDEN_IN_VIRTUAL_TABLE))))
            .take(MAX_COLUMNS)
            .map(|column| column.map(|(name, _)| name))
            .collect::<Result<Vec<String>, _>>()?;
        if columns.is_empty() {
            return Err(Refusal::Unreadable);
        }
        let cells = columns
            .iter()
            .map(|name| {
                let name = quoted(name);
                format!(
                    "CASE WHEN typeof({name}) = 'blob' THEN length({name}) \
                     ELSE CAST({name} AS TEXT) END"
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let select = format!(
            "SELECT {cells} FROM main.{} LIMIT {PAGE_ROWS} OFFSET {offset}",
            quoted(table)
        );
        let mut reading = self.connection.prepare(&select)?;
        let rows = reading
            .query_map([], |row| {
                (0..columns.len())
                    .map(|at| Ok(shown(row.get_ref(at)?)))
                    .collect()
            })?
            .collect::<Result<_, _>>()?;
        Ok(DatabaseRows {
            columns: columns
                .iter()
                .map(|name| name.chars().take(MAX_CELL_CHARS).collect())
                .collect(),
            rows,
        })
    }
}

fn shown(cell: ValueRef<'_>) -> String {
    match cell {
        ValueRef::Null => "NULL".to_owned(),
        ValueRef::Integer(1) => "[blob: 1 byte]".to_owned(),
        ValueRef::Integer(bytes) => format!("[blob: {bytes} bytes]"),
        ValueRef::Real(number) => number.to_string(),
        ValueRef::Text(text) | ValueRef::Blob(text) => {
            let start = &text[..text.len().min(MAX_CELL_CHARS * char::MAX_LEN_UTF8)];
            let shown = String::from_utf8_lossy(start);
            let visible = shown.chars().map(|letter| match letter {
                '\0' => '␀',
                letter => letter,
            });
            visible.take(MAX_CELL_CHARS).collect()
        }
    }
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn tables(connection: &Connection) -> Result<Vec<String>, Refusal> {
    let mut listing = connection.prepare(
        "SELECT name FROM main.sqlite_schema \
         WHERE type = 'table' AND rootpage > 0 AND substr(sql, 1, 13) = 'CREATE TABLE ' \
         AND lower(substr(name, 1, 7)) <> 'sqlite_' ORDER BY name",
    )?;
    let mut tables = Vec::new();
    let mut rows = listing.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        if tables.len() == MAX_TABLES {
            return Err(Refusal::TooManyTables);
        }
        tables.push(name);
    }
    Ok(tables)
}

fn confine(connection: &mut Connection) -> rusqlite::Result<()> {
    for (setting, on) in [
        (DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true),
        (DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false),
        (DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false),
        (DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, false),
    ] {
        connection.set_db_config(setting, on)?;
    }
    for (limit, most) in [
        (Limit::SQLITE_LIMIT_ATTACHED, 0),
        (Limit::SQLITE_LIMIT_WORKER_THREADS, 0),
        (Limit::SQLITE_LIMIT_EXPR_DEPTH, 100),
        (Limit::SQLITE_LIMIT_LENGTH, MAX_DATABASE_BYTES as i32),
    ] {
        connection.set_limit(limit, most)?;
    }
    connection.pragma_update(None, "query_only", true)?;
    connection.pragma_update(None, "cell_size_check", true)?;
    connection.pragma_update(None, "temp_store", "memory")?;
    connection.authorizer(Some(|asked: AuthContext<'_>| match asked.action {
        AuthAction::Select | AuthAction::Read { .. } | AuthAction::Function { .. } => {
            Authorization::Allow
        }
        AuthAction::Pragma {
            pragma_name: "table_xinfo",
            ..
        } => Authorization::Allow,
        _ => Authorization::Deny,
    }))
}
