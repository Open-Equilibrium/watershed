use rusqlite::{Connection, Row};

use crate::database::Database;

const ROWS: &str = "SELECT value FROM (SELECT 1 AS value UNION ALL SELECT 'text')";

fn number(row: &Row<'_>) -> rusqlite::Result<i64> {
    row.get(0)
}

#[test]
fn a_row_that_cannot_be_read_is_an_error_and_never_a_missing_row() {
    let db = Connection::open_in_memory().unwrap();
    let failed = |error: String| error.starts_with("The Meta-Harness store failed: ");
    let all: Result<Vec<i64>, _> = db.all(ROWS, [], number);
    assert!(all.is_err_and(failed));
    assert!(db.found("SELECT 'text'", [], number).is_err_and(failed));
    assert!(db.one("SELECT 'text'", [], number).is_err_and(failed));
    assert_eq!(db.found("SELECT 1", [], number), Ok(Some(1)));
    assert_eq!(db.found("SELECT 1 WHERE 0", [], number), Ok(None));
}
