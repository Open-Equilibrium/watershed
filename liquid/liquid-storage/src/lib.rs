use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

use liquid_core::{
    Action, ActionId, AttachmentId, Commit, Document, Error, Found, Hit, IndexWrite, PageId,
    SourceId, Store, Write, is_chunk_of,
};
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, params};

const VERSION: i64 = 5;

const SCHEMA: &str = "
    CREATE TABLE chunks (
        seq INTEGER PRIMARY KEY,
        document TEXT NOT NULL,
        bytes BLOB NOT NULL
    );
    CREATE INDEX chunks_by_document ON chunks (document, seq);
    CREATE TABLE actions (
        seq INTEGER PRIMARY KEY,
        id TEXT NOT NULL UNIQUE,
        record TEXT NOT NULL
    );
";

const ACTION_DOCUMENTS: &str = "
    CREATE TABLE action_documents (
        seq INTEGER NOT NULL,
        document TEXT NOT NULL
    );
    CREATE INDEX action_documents_by_document ON action_documents (document, seq);
";

const ACTION_DOCUMENT_SEQ: &str =
    "CREATE INDEX IF NOT EXISTS action_documents_by_seq ON action_documents (seq);";

const REVIEWS: &str = "
    CREATE TABLE IF NOT EXISTS reviews (
        seq INTEGER PRIMARY KEY,
        action TEXT NOT NULL UNIQUE,
        hidden INTEGER NOT NULL DEFAULT 0
    );
";

const ATTACHMENTS: &str = "
    CREATE TABLE parts (
        seq INTEGER PRIMARY KEY,
        upload TEXT NOT NULL,
        idx INTEGER NOT NULL,
        bytes BLOB NOT NULL,
        UNIQUE (upload, idx)
    );
    CREATE TABLE attachments (
        id TEXT PRIMARY KEY,
        upload TEXT NOT NULL,
        size INTEGER NOT NULL
    );
";

const DEVICE: &str = "
    CREATE TABLE IF NOT EXISTS device (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS source_paths (
        source TEXT PRIMARY KEY,
        path TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS source_hosts (
        source TEXT PRIMARY KEY,
        host TEXT NOT NULL
    );
    CREATE VIRTUAL TABLE IF NOT EXISTS search USING fts5(
        found UNINDEXED,
        id UNINDEXED,
        page UNINDEXED,
        text,
        tokenize = 'unicode61 remove_diacritics 2'
    );
    CREATE TABLE IF NOT EXISTS search_rows (
        found TEXT NOT NULL,
        id TEXT NOT NULL,
        row INTEGER NOT NULL,
        PRIMARY KEY (found, id)
    );
    CREATE TABLE IF NOT EXISTS search_version (
        one INTEGER PRIMARY KEY CHECK (one = 1),
        version INTEGER NOT NULL
    );
";

pub struct Sqlite {
    connection: Connection,
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::Storage(error.to_string())
}

fn held() -> Error {
    Error::Storage("another Liquid session holds this replica".into())
}

impl Sqlite {
    pub fn open(path: &Path, key: &[u8; 32]) -> Result<Self, Error> {
        let mut connection = Connection::open(path).map_err(failed)?;
        keyed(&connection, key)?;
        connection
            .execute_batch("PRAGMA locking_mode = EXCLUSIVE;")
            .map_err(failed)?;
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|error| match error.sqlite_error_code() {
                Some(ErrorCode::DatabaseBusy) => held(),
                _ => Error::Storage("wrong key, or not a Liquid database".into()),
            })?;
        connection
            .execute_batch("BEGIN EXCLUSIVE; COMMIT;")
            .map_err(|error| match error.sqlite_error_code() {
                Some(ErrorCode::DatabaseBusy) => held(),
                _ => failed(error),
            })?;
        let mode: String = connection
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .map_err(failed)?;
        if mode != "wal" {
            return Err(Error::Storage(format!("journal mode {mode}, not WAL")));
        }
        connection
            .execute_batch(
                "PRAGMA synchronous = FULL; PRAGMA fullfsync = ON; PRAGMA checkpoint_fullfsync = ON; \
                 PRAGMA secure_delete = ON;",
            )
            .map_err(failed)?;
        let create = match version {
            0 => {
                format!("{SCHEMA} {ATTACHMENTS} {ACTION_DOCUMENTS} {ACTION_DOCUMENT_SEQ} {REVIEWS}")
            }
            1 => format!("{ATTACHMENTS} {ACTION_DOCUMENTS} {ACTION_DOCUMENT_SEQ} {REVIEWS}"),
            2 => format!("{ACTION_DOCUMENTS} {ACTION_DOCUMENT_SEQ} {REVIEWS}"),
            3 => format!("{ACTION_DOCUMENT_SEQ} {REVIEWS}"),
            4 => REVIEWS.to_string(),
            VERSION => String::new(),
            newer => {
                return Err(Error::Storage(format!(
                    "schema version {newer} is newer than this Liquid"
                )));
            }
        };
        let transaction = connection.transaction().map_err(failed)?;
        transaction
            .execute_batch(&format!(
                "{create} {DEVICE} \
                 DELETE FROM parts WHERE upload NOT IN (SELECT upload FROM attachments);"
            ))
            .map_err(failed)?;
        if (1..=2).contains(&version) {
            index_actions(&transaction)?;
        }
        if (1..VERSION).contains(&version) {
            index_reviews(&transaction)?;
        }
        transaction
            .execute_batch(&format!("PRAGMA user_version = {VERSION};"))
            .map_err(failed)?;
        transaction.commit().map_err(failed)?;
        Ok(Self { connection })
    }

    pub fn snapshot(source: &Path, key: &[u8; 32], target: &Path) -> Result<(), Error> {
        let connection = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(failed)?;
        keyed(&connection, key)?;
        let target = target
            .to_str()
            .ok_or_else(|| Error::Storage("the snapshot path is not UTF-8".into()))?;
        connection
            .execute("VACUUM INTO ?1", [target])
            .map(drop)
            .map_err(|error| match error.sqlite_error_code() {
                Some(ErrorCode::DatabaseBusy) => held(),
                Some(ErrorCode::NotADatabase) => {
                    Error::Storage("wrong key, or not a Liquid database".into())
                }
                _ => failed(error),
            })
    }
}

fn keyed(connection: &Connection, key: &[u8; 32]) -> Result<(), Error> {
    let mut hex = String::with_capacity(64);
    for byte in key {
        let _ = write!(hex, "{byte:02x}");
    }
    connection
        .execute_batch(&format!("PRAGMA key = \"x'{hex}'\";"))
        .map_err(failed)
}

fn forget(transaction: &rusqlite::Transaction<'_>, attachment: &AttachmentId) -> Result<(), Error> {
    transaction
        .execute(
            "DELETE FROM parts WHERE upload IN \
             (SELECT upload FROM attachments WHERE id = ?1)",
            [attachment.as_str()],
        )
        .and_then(|_| {
            transaction.execute(
                "DELETE FROM attachments WHERE id = ?1",
                [attachment.as_str()],
            )
        })
        .map_err(failed)?;
    Ok(())
}

fn write_chunks(transaction: &rusqlite::Transaction<'_>, writes: &[Write]) -> Result<(), Error> {
    for write in writes {
        match write {
            Write::Append { document, chunk } => {
                transaction
                    .prepare_cached("INSERT INTO chunks (document, bytes) VALUES (?1, ?2)")
                    .and_then(|mut insert| insert.execute(params![document.key(), chunk]))
                    .map_err(failed)?;
            }
            Write::Replace { document, snapshot } => {
                let key = document.key();
                transaction
                    .execute("DELETE FROM chunks WHERE document = ?1", [&key])
                    .and_then(|_| {
                        transaction.execute(
                            "INSERT INTO chunks (document, bytes) VALUES (?1, ?2)",
                            params![key, snapshot],
                        )
                    })
                    .map_err(failed)?;
            }
            Write::Remove { document } => {
                transaction
                    .execute("DELETE FROM chunks WHERE document = ?1", [document.key()])
                    .map_err(failed)?;
            }
            Write::Forget { attachment } => forget(transaction, attachment)?,
        }
    }
    Ok(())
}

fn index_actions(transaction: &rusqlite::Transaction<'_>) -> Result<(), Error> {
    let mut query = transaction
        .prepare("SELECT seq, record FROM actions")
        .map_err(failed)?;
    let rows = query
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(failed)?;
    for row in rows {
        let (seq, record) = row.map_err(failed)?;
        let Ok(action) = serde_json::from_str::<Action>(&record) else {
            continue;
        };
        index_documents(transaction, seq, &action)?;
    }
    Ok(())
}

fn index_reviews(transaction: &rusqlite::Transaction<'_>) -> Result<(), Error> {
    transaction
        .execute("DELETE FROM reviews", [])
        .map_err(failed)?;
    let mut query = transaction
        .prepare("SELECT seq, record FROM actions ORDER BY seq")
        .map_err(failed)?;
    let rows = query
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(failed)?;
    for row in rows {
        let (seq, record) = row.map_err(failed)?;
        let Ok(action) = serde_json::from_str::<Action>(&record) else {
            continue;
        };
        let mut gone = false;
        for (document, _) in &action.changes {
            gone |= !transaction
                .prepare_cached("SELECT EXISTS (SELECT 1 FROM chunks WHERE document = ?1)")
                .and_then(|mut exists| {
                    exists.query_row([document.key()], |row| row.get::<_, bool>(0))
                })
                .map_err(failed)?;
        }
        if gone {
            continue;
        }
        review(transaction, seq, &action, &[])?;
    }
    Ok(())
}

fn review(
    transaction: &rusqlite::Transaction<'_>,
    seq: i64,
    action: &Action,
    redact: &[Action],
) -> Result<(), Error> {
    for id in redact
        .iter()
        .map(|redacted| &redacted.id)
        .chain(liquid_core::settled(action))
    {
        transaction
            .prepare_cached("DELETE FROM reviews WHERE action = ?1")
            .and_then(|mut delete| delete.execute([id.as_str()]))
            .map_err(failed)?;
    }
    let reverting = liquid_core::reverting(action, |id| {
        let record: Option<String> = transaction
            .prepare_cached("SELECT record FROM actions WHERE id = ?1")
            .and_then(|mut select| select.query_row([id.as_str()], |row| row.get(0)))
            .optional()
            .map_err(failed)?;
        Ok::<_, Error>(record.and_then(|record| serde_json::from_str::<Action>(&record).ok()))
    })?;
    for (id, hidden) in reverting {
        transaction
            .prepare_cached("UPDATE reviews SET hidden = ?2 WHERE action = ?1")
            .and_then(|mut update| update.execute(params![id.as_str(), hidden]))
            .map_err(failed)?;
    }
    if liquid_core::reviewable(action) {
        transaction
            .prepare_cached("INSERT INTO reviews (seq, action) VALUES (?1, ?2)")
            .and_then(|mut insert| insert.execute(params![seq, action.id.as_str()]))
            .map_err(failed)?;
    }
    Ok(())
}

fn decoded(
    records: impl Iterator<Item = rusqlite::Result<String>>,
    limit: usize,
    strict: bool,
) -> Result<Vec<Action>, Error> {
    let mut actions = Vec::new();
    for record in records {
        if actions.len() == limit {
            break;
        }
        match serde_json::from_str(&record.map_err(failed)?) {
            Ok(action) => actions.push(action),
            Err(error) if strict => return Err(failed(error)),
            Err(_) => {}
        }
    }
    Ok(actions)
}

fn history_page(
    connection: &Connection,
    documents: Option<&[Document]>,
    before: Option<&ActionId>,
    limit: usize,
    strict: bool,
) -> Result<Vec<Action>, Error> {
    let end: i64 = match before {
        None => i64::MAX,
        Some(id) => connection
            .query_row(
                "SELECT seq FROM actions WHERE id = ?1",
                [id.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(failed)?
            .ok_or(Error::NotFound)?,
    };
    match documents {
        None => {
            let mut query = connection
                .prepare_cached("SELECT record FROM actions WHERE seq < ?1 ORDER BY seq DESC")
                .map_err(failed)?;
            let records = query
                .query_map([end], |row| row.get::<_, String>(0))
                .map_err(failed)?;
            decoded(records, limit, strict)
        }
        Some(documents) => {
            let keys: Vec<String> = documents.iter().map(Document::key).collect();
            let marks = vec!["?"; keys.len()].join(", ");
            let mut query = connection
                .prepare(&format!(
                    "SELECT record FROM actions WHERE seq IN (SELECT seq FROM action_documents \
                     WHERE document IN ({marks}) AND seq < ?) ORDER BY seq DESC"
                ))
                .map_err(failed)?;
            let mut values: Vec<rusqlite::types::Value> =
                keys.into_iter().map(rusqlite::types::Value::Text).collect();
            values.push(rusqlite::types::Value::Integer(end));
            let records = query
                .query_map(rusqlite::params_from_iter(values), |row| {
                    row.get::<_, String>(0)
                })
                .map_err(failed)?;
            decoded(records, limit, strict)
        }
    }
}

fn index_documents(
    transaction: &rusqlite::Transaction<'_>,
    seq: i64,
    action: &Action,
) -> Result<(), Error> {
    let mut documents: Vec<String> = action
        .changes
        .iter()
        .map(|(document, _)| document.key())
        .collect();
    documents.sort();
    documents.dedup();
    for document in documents {
        transaction
            .prepare_cached("INSERT INTO action_documents (seq, document) VALUES (?1, ?2)")
            .and_then(|mut insert| insert.execute(params![seq, document]))
            .map_err(failed)?;
    }
    Ok(())
}

impl Store for Sqlite {
    fn chunks(&mut self, document: &Document) -> Result<Vec<Vec<u8>>, Error> {
        let mut query = self
            .connection
            .prepare_cached("SELECT bytes FROM chunks WHERE document = ?1 ORDER BY seq")
            .map_err(failed)?;
        let rows = query
            .query_map([document.key()], |row| row.get(0))
            .map_err(failed)?;
        rows.collect::<Result<_, _>>().map_err(failed)
    }

    fn commit(&mut self, commit: &Commit<'_>) -> Result<(), Error> {
        let record = serde_json::to_string(commit.action).map_err(failed)?;
        let transaction = self.connection.transaction().map_err(failed)?;
        write_chunks(&transaction, &commit.writes)?;
        for redacted in &commit.redact {
            let seq: i64 = transaction
                .query_row(
                    "SELECT seq FROM actions WHERE id = ?1",
                    [redacted.id.as_str()],
                    |row| row.get(0),
                )
                .map_err(failed)?;
            let record = serde_json::to_string(redacted).map_err(failed)?;
            transaction
                .execute(
                    "UPDATE actions SET record = ?1 WHERE seq = ?2",
                    params![record, seq],
                )
                .and_then(|_| {
                    transaction.execute("DELETE FROM action_documents WHERE seq = ?1", [seq])
                })
                .map_err(failed)?;
            index_documents(&transaction, seq, redacted)?;
        }
        write_index(&transaction, &commit.index)?;
        transaction
            .prepare_cached("INSERT INTO actions (id, record) VALUES (?1, ?2)")
            .and_then(|mut insert| insert.execute(params![commit.action.id.as_str(), record]))
            .map_err(failed)?;
        let seq = transaction.last_insert_rowid();
        index_documents(&transaction, seq, commit.action)?;
        review(&transaction, seq, commit.action, &commit.redact)?;
        let erased = !commit.redact.is_empty()
            || commit
                .writes
                .iter()
                .any(|write| matches!(write, Write::Remove { .. } | Write::Forget { .. }));
        if erased {
            transaction
                .execute("INSERT INTO search(search) VALUES('optimize')", [])
                .map_err(failed)?;
        }
        transaction.commit().map_err(failed)?;
        if erased {
            self.connection
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .ok();
        }
        Ok(())
    }

    fn migrate(&mut self, writes: &[Write]) -> Result<(), Error> {
        let transaction = self.connection.transaction().map_err(failed)?;
        write_chunks(&transaction, writes)?;
        transaction.commit().map_err(failed)
    }

    fn history(&mut self, before: Option<&ActionId>, limit: usize) -> Result<Vec<Action>, Error> {
        history_page(&self.connection, None, before, limit, false)
    }

    fn history_of(
        &mut self,
        documents: &[Document],
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error> {
        history_page(&self.connection, Some(documents), before, limit, false)
    }

    fn reviews(&mut self) -> Result<Vec<Action>, Error> {
        let mut query = self
            .connection
            .prepare_cached(
                "SELECT actions.record FROM reviews JOIN actions ON actions.seq = reviews.seq \
                 WHERE reviews.hidden = 0 ORDER BY reviews.seq DESC",
            )
            .map_err(failed)?;
        let records = query
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(failed)?;
        decoded(records, usize::MAX, false)
    }

    fn history_strict(
        &mut self,
        documents: Option<&[Document]>,
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error> {
        history_page(&self.connection, documents, before, limit, true)
    }

    fn unreadable_after(&mut self, actions: &[ActionId]) -> Result<bool, Error> {
        if actions.is_empty() {
            return Ok(false);
        }
        let marks = vec!["?"; actions.len()].join(", ");
        let oldest: Option<i64> = self
            .connection
            .query_row(
                &format!("SELECT min(seq) FROM actions WHERE id IN ({marks})"),
                rusqlite::params_from_iter(actions.iter().map(ActionId::as_str)),
                |row| row.get(0),
            )
            .map_err(failed)?;
        let Some(oldest) = oldest else {
            return Ok(false);
        };
        let mut query = self
            .connection
            .prepare("SELECT record FROM actions WHERE seq > ?1 ORDER BY seq")
            .map_err(failed)?;
        let records = query
            .query_map([oldest], |row| row.get::<_, String>(0))
            .map_err(failed)?;
        for record in records {
            if serde_json::from_str::<Action>(&record.map_err(failed)?).is_err() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn put_part(&mut self, upload: &str, index: u64, bytes: &[u8]) -> Result<(), Error> {
        let index = i64::try_from(index).map_err(failed)?;
        self.connection
            .prepare_cached("INSERT INTO parts (upload, idx, bytes) VALUES (?1, ?2, ?3)")
            .and_then(|mut insert| insert.execute(params![upload, index, bytes]))
            .map_err(failed)?;
        Ok(())
    }

    fn finish_upload(
        &mut self,
        upload: &str,
        attachment: &AttachmentId,
        size: u64,
        parts: u64,
    ) -> Result<(), Error> {
        let size = i64::try_from(size).map_err(failed)?;
        let transaction = self.connection.transaction().map_err(failed)?;
        let (kept, first, last): (i64, Option<i64>, Option<i64>) = transaction
            .query_row(
                "SELECT count(*), min(idx), max(idx) FROM parts WHERE upload = ?1",
                [upload],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(failed)?;
        let gapless = kept == 0 || (first == Some(0) && last == Some(kept - 1));
        if kept as u64 != parts || !gapless {
            return Err(Error::Storage(format!(
                "the upload has {kept} of its {parts} parts"
            )));
        }
        let added = transaction
            .execute(
                "INSERT OR IGNORE INTO attachments (id, upload, size) VALUES (?1, ?2, ?3)",
                params![attachment.as_str(), upload, size],
            )
            .map_err(failed)?;
        if added == 0 {
            transaction
                .execute(
                    "DELETE FROM parts WHERE upload = ?1 \
                     AND NOT EXISTS (SELECT 1 FROM attachments WHERE upload = ?1)",
                    [upload],
                )
                .map_err(failed)?;
        }
        transaction.commit().map_err(failed)
    }

    fn forget(&mut self, attachment: &AttachmentId) -> Result<(), Error> {
        let transaction = self.connection.transaction().map_err(failed)?;
        forget(&transaction, attachment)?;
        transaction.commit().map_err(failed)
    }

    fn discard_upload(&mut self, upload: &str) -> Result<(), Error> {
        self.connection
            .execute(
                "DELETE FROM parts WHERE upload = ?1 \
                 AND NOT EXISTS (SELECT 1 FROM attachments WHERE upload = ?1)",
                [upload],
            )
            .map_err(failed)?;
        Ok(())
    }

    fn attachment_size(&mut self, attachment: &AttachmentId) -> Result<Option<u64>, Error> {
        let size: Option<i64> = self
            .connection
            .prepare_cached("SELECT size FROM attachments WHERE id = ?1")
            .and_then(|mut query| {
                query
                    .query_row([attachment.as_str()], |row| row.get(0))
                    .optional()
            })
            .map_err(failed)?;
        size.map(|size| u64::try_from(size).map_err(failed))
            .transpose()
    }

    fn part(&mut self, attachment: &AttachmentId, index: u64) -> Result<Option<Vec<u8>>, Error> {
        self.connection
            .prepare_cached(
                "SELECT parts.bytes FROM attachments JOIN parts \
                 ON parts.upload = attachments.upload AND parts.idx = ?2 \
                 WHERE attachments.id = ?1",
            )
            .and_then(|mut query| {
                query
                    .query_row(params![attachment.as_str(), index as i64], |row| row.get(0))
                    .optional()
            })
            .map_err(failed)
    }

    fn remembered(&mut self, key: &str) -> Result<Option<String>, Error> {
        self.connection
            .query_row("SELECT value FROM device WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(failed)
    }

    fn remember(&mut self, key: &str, value: Option<&str>, most: usize) -> Result<(), Error> {
        let most = i64::try_from(most).map_err(failed)?;
        let transaction = self.connection.transaction().map_err(failed)?;
        transaction
            .execute("DELETE FROM device WHERE key = ?1", [key])
            .map_err(failed)?;
        if let Some(value) = value {
            transaction
                .execute(
                    "DELETE FROM device WHERE rowid IN (SELECT rowid FROM device \
                     ORDER BY rowid LIMIT max(0, (SELECT COUNT(*) FROM device) - ?1 + 1))",
                    [most],
                )
                .map_err(failed)?;
            if most > 0 {
                transaction
                    .execute(
                        "INSERT INTO device (key, value) VALUES (?1, ?2)",
                        [key, value],
                    )
                    .map_err(failed)?;
            }
        }
        transaction.commit().map_err(failed)
    }

    fn source_path(&mut self, source: &SourceId) -> Result<Option<String>, Error> {
        self.connection
            .query_row(
                "SELECT path FROM source_paths WHERE source = ?1",
                [source.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(failed)
    }

    fn locate(&mut self, source: &SourceId, path: Option<&str>) -> Result<(), Error> {
        match path {
            Some(path) => self.connection.execute(
                "INSERT INTO source_paths (source, path) VALUES (?1, ?2) \
                 ON CONFLICT (source) DO UPDATE SET path = excluded.path",
                [source.as_str(), path],
            ),
            None => self.connection.execute(
                "DELETE FROM source_paths WHERE source = ?1",
                [source.as_str()],
            ),
        }
        .map_err(failed)?;
        Ok(())
    }

    fn read_through(&mut self, source: &SourceId) -> Result<Option<String>, Error> {
        self.connection
            .query_row(
                "SELECT host FROM source_hosts WHERE source = ?1",
                [source.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(failed)
    }

    fn set_read_through(&mut self, source: &SourceId, host: Option<&str>) -> Result<(), Error> {
        match host {
            Some(host) => self.connection.execute(
                "INSERT INTO source_hosts (source, host) VALUES (?1, ?2) \
                 ON CONFLICT (source) DO UPDATE SET host = excluded.host",
                [source.as_str(), host],
            ),
            None => self.connection.execute(
                "DELETE FROM source_hosts WHERE source = ?1",
                [source.as_str()],
            ),
        }
        .map_err(failed)?;
        Ok(())
    }

    fn index(&mut self, writes: &[IndexWrite], version: Option<u32>) -> Result<(), Error> {
        let transaction = self.connection.transaction().map_err(failed)?;
        write_index(&transaction, writes)?;
        if let Some(version) = version {
            transaction
                .execute(
                    "INSERT INTO search_version (one, version) VALUES (1, ?1) \
                     ON CONFLICT (one) DO UPDATE SET version = excluded.version",
                    [version],
                )
                .map_err(failed)?;
        }
        transaction.commit().map_err(failed)
    }

    fn index_version(&mut self) -> Result<u32, Error> {
        Ok(self
            .connection
            .query_row("SELECT version FROM search_version", [], |row| row.get(0))
            .optional()
            .map_err(failed)?
            .unwrap_or(0))
    }

    fn indexed(&mut self, found: Found, id: &str) -> Result<Vec<(String, String)>, Error> {
        let mut query = self
            .connection
            .prepare_cached(
                "SELECT search_rows.id, search.text FROM search_rows \
                 JOIN search ON search.rowid = search_rows.row \
                 WHERE search_rows.found = ?1 AND search_rows.id >= ?2 AND search_rows.id < ?3",
            )
            .map_err(failed)?;
        let upper = format!("{id}$");
        let mut rows: Vec<(String, String)> = query
            .query_map(params![found.key(), id, upper], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .map_err(failed)?
            .collect::<Result<_, _>>()
            .map_err(failed)?;
        rows.retain(|(row, _)| is_chunk_of(row, id));
        Ok(rows)
    }

    fn text_entries(&mut self) -> Result<Vec<(String, Option<PageId>)>, Error> {
        let mut query = self
            .connection
            .prepare_cached("SELECT id, page FROM search WHERE found = ?1")
            .map_err(failed)?;
        query
            .query_map(params![Found::Text.key()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })
            .map_err(failed)?
            .map(|row| {
                row.map(|(id, page)| (id, page.as_deref().and_then(PageId::parse)))
                    .map_err(failed)
            })
            .collect()
    }

    fn search(&mut self, words: &[String], found: Found, limit: usize) -> Result<Vec<Hit>, Error> {
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let mut matched: HashMap<String, f64> = HashMap::new();
        for (index, word) in words.iter().enumerate() {
            let here = sections_with(&self.connection, word, found)?;
            matched = if index == 0 {
                here
            } else {
                matched
                    .into_iter()
                    .filter_map(|(block, rank)| here.get(&block).map(|more| (block, rank + more)))
                    .collect()
            };
            if matched.is_empty() {
                return Ok(Vec::new());
            }
        }
        let mut ranked: Vec<(String, f64)> = matched.into_iter().collect();
        ranked.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let any = words
            .iter()
            .map(|word| prefix(word))
            .collect::<Vec<_>>()
            .join(" OR ");
        let mut hits = Vec::new();
        for (id, _) in ranked.into_iter().take(limit) {
            let upper = format!("{id}$");
            let shown = self
                .connection
                .prepare_cached(
                    "SELECT page, CASE WHEN found IN ('text', 'row') \
                     THEN snippet(search, 3, '', '', '…', 12) ELSE text END FROM search \
                     WHERE search MATCH ?1 AND found = ?2 AND rowid IN (\
                       SELECT row FROM search_rows \
                       WHERE found = ?2 AND id >= ?3 AND id < ?4) ORDER BY rank LIMIT 1",
                )
                .map_err(failed)?
                .query_row(params![any, found.key(), id, upper], |row| {
                    Ok((row.get::<_, Option<String>>(0)?, row.get::<_, String>(1)?))
                })
                .optional()
                .map_err(failed)?;
            if let Some((page, text)) = shown {
                hits.push(Hit {
                    found,
                    id,
                    page: page.as_deref().and_then(PageId::parse),
                    text,
                });
            }
        }
        Ok(hits)
    }
}

fn sections_with(
    connection: &Connection,
    word: &str,
    found: Found,
) -> Result<HashMap<String, f64>, Error> {
    connection
        .prepare_cached(
            "SELECT block, MIN(rank) FROM (SELECT CASE WHEN instr(id, '#') > 0 \
               THEN substr(id, 1, instr(id, '#') - 1) ELSE id END AS block, rank \
             FROM search WHERE search MATCH ?1 AND found = ?2) GROUP BY block",
        )
        .map_err(failed)?
        .query_map(params![prefix(word), found.key()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)
}

fn prefix(word: &str) -> String {
    format!("\"{}\"*", word.replace('"', ""))
}

fn write_index(
    transaction: &rusqlite::Transaction<'_>,
    writes: &[IndexWrite],
) -> Result<(), Error> {
    for write in writes {
        let key = [write.found.key(), write.id.as_str()];
        let row: Option<i64> = transaction
            .query_row(
                "SELECT row FROM search_rows WHERE found = ?1 AND id = ?2",
                key,
                |row| row.get(0),
            )
            .optional()
            .map_err(failed)?;
        if let Some(row) = row {
            transaction
                .execute("DELETE FROM search WHERE rowid = ?1", [row])
                .and_then(|_| {
                    transaction.execute("DELETE FROM search_rows WHERE found = ?1 AND id = ?2", key)
                })
                .map_err(failed)?;
        }
        if let Some(entry) = &write.entry {
            transaction
                .prepare_cached(
                    "INSERT INTO search (found, id, page, text) VALUES (?1, ?2, ?3, ?4)",
                )
                .and_then(|mut insert| {
                    insert.execute(params![
                        write.found.key(),
                        write.id,
                        entry.page.as_ref().map(PageId::as_str),
                        entry.text
                    ])
                })
                .and_then(|_| {
                    transaction.execute(
                        "INSERT INTO search_rows (found, id, row) VALUES (?1, ?2, ?3)",
                        params![write.found.key(), write.id, transaction.last_insert_rowid()],
                    )
                })
                .map_err(failed)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let name = format!("liquid-storage-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn scalar(connection: &Connection, sql: &str) -> i64 {
        connection.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    fn parts(store: &Sqlite) -> i64 {
        scalar(&store.connection, "SELECT count(*) FROM parts")
    }

    #[test]
    fn a_file_added_twice_is_kept_once_and_an_unfinished_one_goes_at_the_next_open() {
        let dir = scratch("parts");
        let path = dir.join("replica.db");
        let mut store = Sqlite::open(&path, &[1; 32]).unwrap();
        let id = AttachmentId::parse(&"a".repeat(64)).unwrap();
        for upload in ["first", "second"] {
            store.put_part(upload, 0, b"tram").unwrap();
            store.put_part(upload, 1, b"28").unwrap();
            store.finish_upload(upload, &id, 6, 2).unwrap();
        }
        assert_eq!(parts(&store), 2, "the second copy's parts are dropped");
        store.finish_upload("first", &id, 6, 2).unwrap();
        assert_eq!(parts(&store), 2, "finishing again keeps the kept parts");
        store.discard_upload("first").unwrap();
        assert_eq!(parts(&store), 2, "a finished attachment's parts stay");
        store.put_part("gap", 0, b"a").unwrap();
        store.put_part("gap", 2, b"c").unwrap();
        let other = AttachmentId::parse(&"b".repeat(64)).unwrap();
        let gapped = store.finish_upload("gap", &other, 2, 2);
        assert!(gapped.is_err(), "parts must run from 0 without a gap");
        store.discard_upload("gap").unwrap();
        assert!(store.put_part("wrap", u64::MAX, b"z").is_err());
        store.put_part("unfinished", 0, b"castle").unwrap();
        store.put_part("discarded", 0, b"river").unwrap();
        store.discard_upload("discarded").unwrap();
        assert_eq!(parts(&store), 3);
        drop(store);

        let mut store = Sqlite::open(&path, &[1; 32]).unwrap();
        assert_eq!(parts(&store), 2, "the unfinished upload is gone");
        assert_eq!(store.part(&id, 1).unwrap().as_deref(), Some(&b"28"[..]));
        assert_eq!(store.attachment_size(&id).unwrap(), Some(6));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_replica_of_the_first_schema_gains_attachments() {
        let path = scratch("upgrade").join("replica.db");
        let hex = "01".repeat(32);
        let sql = format!(
            r#"PRAGMA key = "x'{hex}'";
            CREATE TABLE chunks (seq INTEGER PRIMARY KEY, document TEXT NOT NULL, bytes BLOB NOT NULL);
            CREATE TABLE actions (seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, record TEXT NOT NULL);
            PRAGMA user_version = 1;"#
        );
        Connection::open(&path)
            .unwrap()
            .execute_batch(&sql)
            .unwrap();

        let mut store = Sqlite::open(&path, &[1; 32]).unwrap();
        assert_eq!(scalar(&store.connection, "PRAGMA user_version"), VERSION);
        let id = AttachmentId::parse(&"b".repeat(64)).unwrap();
        store.put_part("upload", 0, b"tram").unwrap();
        store.finish_upload("upload", &id, 4, 1).unwrap();
        assert_eq!(store.attachment_size(&id).unwrap(), Some(4));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_replica_of_the_previous_schema_gains_the_action_index() {
        let path = scratch("action-index").join("replica.db");
        let hex = "02".repeat(32);
        drop(Sqlite::open(&path, &[2; 32]).unwrap());
        Connection::open(&path)
            .unwrap()
            .execute_batch(&format!(
                r#"PRAGMA key = "x'{hex}'";
                DROP INDEX IF EXISTS action_documents_by_seq;
                PRAGMA user_version = 3;"#
            ))
            .unwrap();

        let store = Sqlite::open(&path, &[2; 32]).unwrap();
        assert_eq!(scalar(&store.connection, "PRAGMA user_version"), VERSION);
        assert_eq!(
            scalar(
                &store.connection,
                "SELECT count(*) FROM sqlite_master \
                 WHERE type = 'index' AND name = 'action_documents_by_seq'"
            ),
            1
        );
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
