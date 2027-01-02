use std::cmp::Reverse;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use liquid_core::{
    Action, ActionId, AttachmentId, Commit, Document, Error, Found, IndexMatch, IndexWrite,
    KeptKind, LOOSE_CHUNKS, MAX_DEVICE_VALUES, MAX_LOOSE_BYTES, PageId, SourceId, Store, Unopened,
    Write, check_kept,
};
use rusqlite::{
    Connection, ErrorCode, OpenFlags, OptionalExtension, Params, config::DbConfig, params,
    types::FromSql,
};

#[cfg(test)]
mod power_cut;
mod records;
mod search;
use records::{Changing, Records, newest_first, pack_next, seq_of};
use search::write_index;

const VERSION: i64 = 16;

const PAGE: u64 = 4096;

const UPLOAD_ROOM: usize = 8 << 20;

const SCHEMA: &str = "
    CREATE TABLE chunks (seq INTEGER PRIMARY KEY, document TEXT NOT NULL, bytes BLOB NOT NULL);
    CREATE INDEX chunks_by_document ON chunks (document, seq);
    CREATE TABLE actions (seq INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, record TEXT NOT NULL);
    CREATE TABLE parts (seq INTEGER PRIMARY KEY, upload TEXT NOT NULL, idx INTEGER NOT NULL,
                        bytes BLOB NOT NULL, UNIQUE (upload, idx));
    CREATE TABLE attachments (id TEXT PRIMARY KEY, upload TEXT NOT NULL, size INTEGER NOT NULL);
    CREATE TABLE action_documents (seq INTEGER NOT NULL, document TEXT NOT NULL);
    CREATE INDEX action_documents_by_document ON action_documents (document, seq);
    CREATE INDEX action_documents_by_seq ON action_documents (seq);
    CREATE TABLE reviews (seq INTEGER PRIMARY KEY, action TEXT NOT NULL UNIQUE,
                          hidden INTEGER NOT NULL DEFAULT 0);
    CREATE TABLE action_targets (target INTEGER NOT NULL, seq INTEGER NOT NULL,
                                 PRIMARY KEY (target, seq)) WITHOUT ROWID;
    CREATE INDEX action_targets_by_seq ON action_targets (seq);
    CREATE TABLE device (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    CREATE TABLE kept (
        kind TEXT NOT NULL, id TEXT NOT NULL, value TEXT NOT NULL, UNIQUE (kind, id)
    );
    CREATE TABLE source_paths (source TEXT PRIMARY KEY, path TEXT NOT NULL);
    CREATE TABLE source_hosts (source TEXT PRIMARY KEY, host TEXT NOT NULL);
    CREATE VIRTUAL TABLE search USING fts5(
        found UNINDEXED, id UNINDEXED, page UNINDEXED, text, held_by UNINDEXED, tokenize = 'unicode61 remove_diacritics 2'
    );
    CREATE TABLE search_rows (
        found TEXT NOT NULL, id TEXT NOT NULL, row INTEGER NOT NULL, PRIMARY KEY (found, id)
    );
    CREATE TABLE search_version (
        one INTEGER PRIMARY KEY CHECK (one = 1), version INTEGER NOT NULL
    );
";

type Touched = HashSet<Document>;

pub struct Watch(Arc<Mutex<Touched>>);

impl Watch {
    pub fn overlaps(&self, read: &Touched, listed: bool) -> bool {
        let written = self.0.lock().unwrap_or_else(|e| e.into_inner());
        written.contains(&Document::Workspace)
            || (listed && !written.is_empty())
            || !written.is_disjoint(read)
    }
}

pub struct Sqlite {
    watching: Vec<Weak<Mutex<Touched>>>,
    pending: Touched,
    connection: Connection,
    excerpts: Option<Box<Connection>>,
    uploading: HashSet<String>,
    room: PathBuf,
    logged: bool,
    trial: bool,
}

fn failed(error: impl std::fmt::Display + 'static) -> Error {
    if let Some(sql) = (&error as &dyn std::any::Any).downcast_ref::<rusqlite::Error>()
        && matches!(
            sql.sqlite_error_code(),
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
        )
    {
        return Error::Unopened(Unopened::Damaged);
    }
    Error::Storage(error.to_string())
}

fn taken_back() -> Error {
    failed("the disk refused to write it, so nothing was changed")
}

fn keep_log(db: &Connection, keep: bool) -> Result<(), Error> {
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, keep)
        .map(drop)
        .map_err(failed)
}

fn open_error(error: rusqlite::Error) -> Error {
    match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy) => Error::Unopened(Unopened::Held),
        Some(ErrorCode::NotADatabase) => Error::Unopened(Unopened::WrongKey),
        _ => failed(error),
    }
}

fn execute(db: &Connection, sql: &str, values: impl Params) -> Result<usize, Error> {
    db.prepare_cached(sql)
        .and_then(|mut stmt| stmt.execute(values))
        .map_err(failed)
}

fn scalar<T: FromSql>(db: &Connection, sql: &str, values: impl Params) -> rusqlite::Result<T> {
    db.prepare_cached(sql)?.query_row(values, |row| row.get(0))
}

fn lookup<T: FromSql>(db: &Connection, sql: &str, values: impl Params) -> Result<Option<T>, Error> {
    scalar(db, sql, values).optional().map_err(failed)
}

fn collect<T, C: FromIterator<T>>(
    db: &Connection,
    sql: &str,
    values: impl Params,
    read: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Result<C, Error> {
    db.prepare_cached(sql)
        .map_err(failed)?
        .query_map(values, read)
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)
}

impl Sqlite {
    pub fn commit_group(&mut self, group: &[Commit<'_>]) -> Result<(), Error> {
        let mut changes = self.watched().then(Touched::new);
        let tx = self.writing()?.savepoint().map_err(failed)?;
        let mut erased = false;
        for commit in group {
            let seq = records::add(&tx, commit.action)?;
            write_chunks(&tx, &commit.writes, &mut changes)?;
            let redacted = records::redact(&tx, &commit.redact)?;
            for (seq, action) in redacted.into_iter().zip(&commit.redact) {
                execute(&tx, "DELETE FROM action_targets WHERE seq = ?1", [seq])?;
                index_targets(&tx, seq, action)?;
            }
            write_index(&tx, &commit.index)?;
            if let Some(changes) = &mut changes {
                changes.extend(search::tables(&commit.index));
            }
            index_targets(&tx, seq, commit.action)?;
            review(&tx, seq, commit.action, &commit.redact)?;
            erased |= !commit.redact.is_empty()
                || commit
                    .writes
                    .iter()
                    .any(|write| matches!(write, Write::Remove { .. } | Write::Forget { .. }));
        }
        if erased {
            execute(&tx, "INSERT INTO search(search) VALUES('optimize')", [])?;
        }
        tx.commit().map_err(failed)?;
        if let Some(changes) = changes {
            self.note(changes);
        }
        if erased {
            let _ = self.clear_log();
        }
        Ok(())
    }

    pub fn watch(&mut self) -> Watch {
        let written = Arc::default();
        self.watching.retain(|watch| watch.strong_count() > 0);
        self.watching.push(Arc::downgrade(&written));
        Watch(written)
    }

    fn watched(&self) -> bool {
        self.watching.iter().any(|watch| watch.strong_count() > 0)
    }

    fn note(&mut self, changed: impl IntoIterator<Item = Document>) {
        if !self.watched() {
            return;
        }
        if self.trial {
            return self.pending.extend(changed);
        }
        let changed = Touched::from_iter(changed);
        for written in self.watching.iter().filter_map(Weak::upgrade) {
            let mut written = written.lock().unwrap_or_else(|e| e.into_inner());
            written.extend(changed.iter().cloned());
        }
    }

    pub fn open(path: &Path, key: &[u8; 32]) -> Result<Self, Error> {
        Self::open_at(path, key, true)
    }

    pub fn open_at(path: &Path, key: &[u8; 32], create: bool) -> Result<Self, Error> {
        let beside = |suffix: &str| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            PathBuf::from(name)
        };
        let had_a_log = beside("-wal").exists();
        let room = beside("-room");
        let mut flags = OpenFlags::default();
        flags.set(OpenFlags::SQLITE_OPEN_CREATE, create);
        let mut connection = Connection::open_with_flags(path, flags).map_err(failed)?;
        keep_log(&connection, had_a_log)?;
        keyed(&connection, key)?;
        let db = &connection;
        db.execute_batch("PRAGMA locking_mode = EXCLUSIVE;")
            .map_err(failed)?;
        let version: i64 = scalar(db, "PRAGMA user_version", []).map_err(open_error)?;
        match version {
            0 if !create => return Err(Error::NotFound),
            0 | VERSION => {}
            1..VERSION => return Err(Error::Unopened(Unopened::Older)),
            _ => return Err(Error::Unopened(Unopened::Newer { version })),
        }
        let length = std::fs::metadata(path).map_err(failed)?.len();
        if (1..PAGE).contains(&length) {
            return Err(Error::Unopened(Unopened::WrongKey));
        }
        if version == 0 {
            db.execute_batch("PRAGMA auto_vacuum = INCREMENTAL")
                .map_err(failed)?;
        }
        db.execute_batch("BEGIN EXCLUSIVE; COMMIT;")
            .map_err(open_error)?;
        if lost_its_workspace(db)? {
            return Err(Error::Unopened(Unopened::WrongKey));
        }
        keep_log(db, false)?;
        let _ = std::fs::remove_file(&room);
        let mode: String = scalar(db, "PRAGMA journal_mode = WAL", []).map_err(failed)?;
        if mode != "wal" {
            return Err(failed(format!("journal mode {mode}, not WAL")));
        }
        db.execute_batch(FLUSHED).map_err(failed)?;
        db.execute_batch(
            "PRAGMA fullfsync = ON; PRAGMA checkpoint_fullfsync = ON;
             PRAGMA secure_delete = ON;",
        )
        .map_err(failed)?;
        if version == 0 {
            let tx = connection.transaction().map_err(failed)?;
            tx.execute_batch(SCHEMA).map_err(failed)?;
            tx.execute_batch(records::SCHEMA).map_err(failed)?;
            tx.pragma_update(None, "user_version", VERSION)
                .map_err(failed)?;
            tx.commit().map_err(failed)?;
        }
        Ok(Self {
            connection,
            excerpts: None,
            uploading: HashSet::new(),
            room,
            logged: had_a_log,
            trial: false,
            watching: Vec::new(),
            pending: Touched::new(),
        })
    }

    fn writing(&mut self) -> Result<&mut Connection, Error> {
        match self.trial && self.connection.is_autocommit() {
            true => Err(taken_back()),
            false => Ok(&mut self.connection),
        }
    }

    fn end_upload(&mut self, upload: &str) -> bool {
        let begun = self.uploading.remove(upload);
        if self.uploading.is_empty() {
            let _ = std::fs::remove_file(&self.room);
        }
        begun
    }

    fn merged_later<T>(
        &mut self,
        step: impl FnOnce(&mut Connection) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let done = step(self.writing()?);
        self.connection.execute_batch(FLUSHED).map_err(failed)?;
        done
    }

    #[cfg(feature = "test-unsynced")]
    pub fn unsynced(self) -> Result<Self, Error> {
        self.connection
            .execute_batch("PRAGMA synchronous = OFF;")
            .map_err(failed)?;
        Ok(self)
    }

    #[cfg(feature = "test-unsynced")]
    pub fn saved_by_another_liquid(self, newer: bool) -> Result<(), Error> {
        let version = if newer { VERSION + 1 } else { VERSION - 1 };
        self.connection
            .pragma_update(None, "user_version", version)
            .map_err(failed)
    }

    pub fn snapshot(source: &Path, key: &[u8; 32], target: &Path) -> Result<(), Error> {
        let db = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(failed)?;
        keyed(&db, key)?;
        let target = target
            .to_str()
            .ok_or_else(|| failed("the snapshot path is not UTF-8"))?;
        db.execute("VACUUM INTO ?1", [target])
            .map(drop)
            .map_err(open_error)
    }
}

const SPILLS: &str = "PRAGMA cache_spill = ON";

fn lost_its_workspace(db: &Connection) -> Result<bool, Error> {
    let tables = "SELECT name FROM sqlite_schema WHERE type = 'table'
                  AND name NOT IN ('search_data', 'search_config')";
    let tables: Vec<String> = collect(db, tables, [], |row| row.get(0))?;
    let root = "SELECT EXISTS (SELECT 1 FROM chunks WHERE document = ?1)";
    let chunks = tables.iter().any(|table| table == "chunks");
    if chunks && scalar(db, root, [Document::Workspace.key()]).map_err(failed)? {
        return Ok(false);
    }
    for table in tables {
        let held = format!("SELECT EXISTS (SELECT 1 FROM \"{table}\")");
        if scalar(db, &held, []).map_err(failed)? {
            return Ok(true);
        }
    }
    Ok(false)
}

const FLUSHED: &str = "PRAGMA synchronous = FULL; PRAGMA wal_autocheckpoint = 1000;";

fn keyed(connection: &Connection, key: &[u8; 32]) -> Result<(), Error> {
    let mut hex = String::with_capacity(64);
    for byte in key {
        let _ = write!(hex, "{byte:02x}");
    }
    connection
        .execute_batch(&format!("PRAGMA key = \"x'{hex}'\";"))
        .map_err(|_| failed("cannot set the replica key"))
}

fn forget(db: &Connection, attachment: &AttachmentId) -> Result<(), Error> {
    execute(
        db,
        "DELETE FROM attachments WHERE id = ?1",
        [attachment.as_str()],
    )?;
    Ok(())
}

fn write_chunks(
    db: &Connection,
    writes: &[Write],
    changes: &mut Option<Touched>,
) -> Result<(), Error> {
    let delete = "DELETE FROM chunks WHERE document = ?1";
    let remove = |document: &Document| execute(db, delete, [document.key()]);
    let count = |kind: KeptKind| {
        let sql = "SELECT COUNT(*) FROM kept WHERE kind = ?1";
        let count: i64 = scalar(db, sql, [kind.word()]).map_err(failed)?;
        usize::try_from(count).map_err(failed)
    };
    check_kept(writes, count, |kind, id| Ok(kept(db, kind, id)?.is_some()))?;
    for write in writes {
        if let Some(changes) = changes {
            match write {
                Write::Keep {
                    kind: KeptKind::Typing,
                    ..
                } => {}
                Write::Append { document, .. }
                | Write::Replace { document, .. }
                | Write::Remove { document } => {
                    changes.insert(document.clone());
                    if matches!(document, Document::Area(_)) {
                        changes.insert(Document::Workspace);
                    }
                }
                _ => {
                    changes.insert(Document::Workspace);
                }
            }
        }
        let (document, bytes) = match write {
            Write::Append { document, chunk } => (document, chunk),
            Write::Replace { document, snapshot } => {
                remove(document)?;
                (document, snapshot)
            }
            Write::Remove { document } => {
                remove(document)?;
                if let Document::Source(source) = document {
                    for table in ["source_paths", "source_hosts"] {
                        let sql = format!("DELETE FROM {table} WHERE source = ?1");
                        execute(db, &sql, [source.as_str()])?;
                    }
                }
                continue;
            }
            Write::Forget { attachment } => {
                forget(db, attachment)?;
                continue;
            }
            Write::Remember { key, value } => {
                remember(db, key, value.as_deref(), MAX_DEVICE_VALUES)?;
                continue;
            }
            Write::Keep { kind, id, value } => {
                keep(db, *kind, id, value.as_deref())?;
                continue;
            }
        };
        execute(
            db,
            "INSERT INTO chunks (document, bytes) VALUES (?1, ?2)",
            params![document.key(), bytes],
        )?;
    }
    Ok(())
}

fn held(db: &Connection, document: &Document, chunks: &[Vec<u8>]) -> Result<Option<i64>, Error> {
    let mut stored = db
        .prepare_cached("SELECT seq, bytes FROM chunks WHERE document = ?1 ORDER BY seq")
        .map_err(failed)?;
    let mut stored = stored.query([document.key()]).map_err(failed)?;
    let mut first = None;
    for chunk in chunks {
        let Some(row) = stored.next().map_err(failed)? else {
            return Ok(None);
        };
        if row.get_ref(1).map_err(failed)?.as_blob().map_err(failed)? != chunk {
            return Ok(None);
        }
        first = first.or(Some(row.get(0).map_err(failed)?));
    }
    Ok(first)
}

fn kept(db: &Connection, kind: KeptKind, id: &str) -> Result<Option<String>, Error> {
    let sql = "SELECT value FROM kept WHERE kind = ?1 AND id = ?2";
    lookup(db, sql, [kind.word(), id])
}

fn keep(db: &Connection, kind: KeptKind, id: &str, value: Option<&str>) -> Result<(), Error> {
    let Some(value) = value else {
        let sql = "DELETE FROM kept WHERE kind = ?1 AND id = ?2";
        return execute(db, sql, [kind.word(), id]).map(drop);
    };
    let sql = "INSERT INTO kept (kind, id, value) VALUES (?1, ?2, ?3)
               ON CONFLICT (kind, id) DO UPDATE SET value = excluded.value";
    execute(db, sql, [kind.word(), id, value]).map(drop)
}

fn remember(db: &Connection, key: &str, value: Option<&str>, most: usize) -> Result<(), Error> {
    let most = i64::try_from(most).map_err(failed)?;
    execute(db, "DELETE FROM device WHERE key = ?1", [key])?;
    if let Some(value) = value {
        let evict = "DELETE FROM device WHERE rowid IN (SELECT rowid FROM device
                     ORDER BY rowid LIMIT max(0, (SELECT COUNT(*) FROM device) - ?1 + 1))";
        execute(db, evict, [most])?;
        if most > 0 {
            let insert = "INSERT INTO device (key, value) VALUES (?1, ?2)";
            execute(db, insert, [key, value])?;
        }
    }
    Ok(())
}

fn index_targets(db: &Connection, seq: i64, action: &Action) -> Result<(), Error> {
    let insert = "INSERT OR IGNORE INTO action_targets (target, seq) VALUES (?1, ?2)";
    for target in liquid_core::targets(action) {
        if let Some(target) = seq_of(db, target)? {
            execute(db, insert, params![target, seq])?;
        }
    }
    Ok(())
}

fn review(db: &Connection, seq: i64, action: &Action, redact: &[Action]) -> Result<(), Error> {
    for id in liquid_core::settled(action, redact) {
        execute(db, "DELETE FROM reviews WHERE action = ?1", [id.as_str()])?;
    }
    let reverting =
        liquid_core::reverting(action, |id| action_of(db, id), |ids| targeting(db, ids))?;
    for (id, hidden) in reverting {
        let update = "UPDATE reviews SET hidden = ?2 WHERE action = ?1";
        execute(db, update, params![id.as_str(), hidden])?;
    }
    if liquid_core::reviewable(action) {
        let add = "INSERT INTO reviews (seq, action) VALUES (?1, ?2)";
        execute(db, add, params![seq, action.id.as_str()])?;
    }
    Ok(())
}

fn targeting(db: &Connection, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
    let sql = "WITH RECURSIVE found (seq) AS (
                   SELECT seq FROM action_targets
                   WHERE target IN (SELECT value FROM json_each(?1))
                   UNION
                   SELECT action_targets.seq FROM action_targets
                   JOIN found ON found.seq = action_targets.target
               )
               SELECT seq FROM found ORDER BY seq DESC";
    let named = listed(seqs_named(db, ids)?.into_iter());
    let seqs: Vec<i64> = collect(db, sql, [named], |row| row.get(0))?;
    actions_at(db, seqs.into_iter().map(Ok), usize::MAX, false)
}

fn action_of(db: &Connection, id: &ActionId) -> Result<Option<Action>, Error> {
    let Some(seq) = seq_of(db, id)? else {
        return Ok(None);
    };
    let record = Records::of(db).at(seq)?;
    Ok(record.and_then(|record| serde_json::from_str(&record).ok()))
}

const PAGES_A_STEP: i64 = 128;

fn give_back(db: &Connection) -> Result<bool, Error> {
    let number = |pragma: &str| scalar::<i64>(db, pragma, []).map_err(failed);
    let free = number("PRAGMA freelist_count")?;
    if number("PRAGMA auto_vacuum")? == 0 || free * 10 <= number("PRAGMA page_count")? {
        return Ok(false);
    }
    let sql = format!("PRAGMA incremental_vacuum({PAGES_A_STEP})");
    let _: Vec<()> = collect(db, &sql, [], |_| Ok(()))?;
    Ok(true)
}

fn seqs_named(db: &Connection, ids: &[ActionId]) -> Result<Vec<i64>, Error> {
    let seqs = ids.iter().map(|id| seq_of(db, id));
    Ok(seqs
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect())
}

fn listed<T: Into<serde_json::Value>>(values: impl Iterator<Item = T>) -> String {
    serde_json::Value::from_iter(values).to_string()
}

fn actions_at(
    db: &Connection,
    seqs: impl IntoIterator<Item = Result<i64, Error>>,
    limit: usize,
    strict: bool,
) -> Result<Vec<Action>, Error> {
    let mut records = Records::of(db);
    let mut actions = Vec::new();
    for seq in seqs {
        if actions.len() == limit {
            break;
        }
        if let Some(record) = records.at(seq?)? {
            actions.extend(read(&record, strict)?);
        }
    }
    Ok(actions)
}

fn read(record: &str, strict: bool) -> Result<Option<Action>, Error> {
    match serde_json::from_str(record) {
        Ok(action) => Ok(Some(action)),
        Err(error) if strict => Err(failed(error)),
        Err(_) => Ok(None),
    }
}

fn unreadable(db: &Connection, sql: &str, values: impl Params) -> Result<bool, Error> {
    let mut query = db.prepare_cached(sql).map_err(failed)?;
    let mut rows = query.query(values).map_err(failed)?;
    while let Some(row) = rows.next().map_err(failed)? {
        let record: String = row.get(0).map_err(failed)?;
        if serde_json::from_str::<Action>(&record).is_err() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn history_page(
    db: &Connection,
    documents: Option<&[Document]>,
    before: Option<&ActionId>,
    limit: usize,
    strict: bool,
) -> Result<Vec<Action>, Error> {
    let end: i64 = match before {
        None => i64::MAX,
        Some(id) => seq_of(db, id)?.ok_or(Error::NotFound)?,
    };
    let Some(documents) = documents else {
        let mut actions = Vec::new();
        if limit > 0 {
            newest_first(db, end, |_, record| {
                actions.extend(read(record, strict)?);
                Ok(actions.len() < limit)
            })?;
        }
        return Ok(actions);
    };
    if strict && before.is_none() {
        let missing = "SELECT record FROM actions a WHERE NOT EXISTS
                       (SELECT 1 FROM action_documents d WHERE d.seq = a.seq)";
        if unreadable(db, missing, [])? {
            return Err(failed("an unindexed action is unreadable"));
        }
    }
    let changing = Changing::newest_first(db, documents, end, limit);
    actions_at(db, changing, limit, strict)
}

impl Store for Sqlite {
    fn stored_pages(&mut self) -> Result<Vec<PageId>, Error> {
        let sql = "SELECT DISTINCT substr(document, 6) FROM chunks WHERE document GLOB 'page/*'";
        collect(&self.connection, sql, [], |row| {
            PageId::parse(&row.get::<_, String>(0)?).ok_or(rusqlite::Error::InvalidQuery)
        })
    }

    fn chunks(&mut self, document: &Document) -> Result<Vec<Vec<u8>>, Error> {
        let sql = "SELECT bytes FROM chunks WHERE document = ?1 ORDER BY seq";
        collect(&self.connection, sql, [document.key()], |row| row.get(0))
    }

    fn commit(&mut self, commit: &Commit<'_>) -> Result<(), Error> {
        self.commit_group(std::slice::from_ref(commit))
    }

    fn begin_trial(&mut self) -> Result<(), Error> {
        let begins = "PRAGMA cache_spill = OFF; SAVEPOINT trial";
        let begun = self.connection.execute_batch(begins).map_err(failed);
        self.trial = begun.is_ok();
        if begun.is_err() {
            let _ = self.connection.execute_batch(SPILLS);
        }
        begun
    }

    fn end_trial(&mut self, keeps: bool) -> Result<(), Error> {
        let writing = self.writing().map(drop);
        self.trial = false;
        let db = &self.connection;
        let ended = writing.and_then(|()| match keeps {
            true => db.execute_batch("RELEASE trial").map_err(failed),
            false => Ok(()),
        });
        let taken = match db.is_autocommit() {
            true => Ok(()),
            false => db.execute_batch("ROLLBACK").map_err(failed),
        };
        let _ = db.execute_batch(SPILLS);
        let changed = std::mem::take(&mut self.pending);
        taken.and(ended)?;
        if keeps {
            self.note(changed);
        }
        Ok(())
    }

    fn clear_log(&mut self) -> Result<(), Error> {
        let busy: i64 =
            scalar(&self.connection, "PRAGMA wal_checkpoint(TRUNCATE)", []).map_err(failed)?;
        if busy != 0 {
            return Err(failed("the log is still read"));
        }
        Ok(())
    }

    fn tidy(&mut self) -> Result<bool, Error> {
        if self.logged {
            self.clear_log()?;
            self.logged = false;
            return Ok(true);
        }
        let uploading = listed(self.uploading.iter().map(String::as_str));
        let worked = self.merged_later(|db| {
            db.execute_batch("PRAGMA wal_autocheckpoint = 0")
                .map_err(failed)?;
            let tx = db.savepoint().map_err(failed)?;
            let remove = "DELETE FROM parts WHERE seq IN (
                SELECT seq FROM parts WHERE upload NOT IN (SELECT upload FROM attachments)
                AND upload NOT IN (SELECT value FROM json_each(?1)) ORDER BY upload, idx LIMIT 2)";
            let worked = execute(&tx, remove, [uploading])? > 0 || pack_next(&tx)?;
            tx.commit().map_err(failed)?;
            Ok(worked || give_back(db)?)
        });
        if worked.is_err() {
            let _ = self.clear_log();
        }
        self.logged = worked?;
        Ok(self.logged)
    }

    fn replace(
        &mut self,
        document: &Document,
        chunks: &[Vec<u8>],
        snapshot: Vec<u8>,
    ) -> Result<Option<usize>, Error> {
        self.merged_later(|db| {
            let tx = db.savepoint().map_err(failed)?;
            let Some(from) = held(&tx, document, chunks)? else {
                return Ok(None);
            };
            let key = document.key();
            let sql = "DELETE FROM chunks WHERE document = ?1 AND seq IN
                           (SELECT seq FROM chunks WHERE document = ?1 ORDER BY seq LIMIT ?2)";
            execute(&tx, sql, params![key, chunks.len() as i64])?;
            let sql = "INSERT INTO chunks (seq, document, bytes) VALUES (?1, ?2, ?3)";
            execute(&tx, sql, params![from, key, snapshot])?;
            let sql = "SELECT count(*) - 1 FROM chunks WHERE document = ?1";
            let later: i64 = scalar(&tx, sql, [key]).map_err(failed)?;
            tx.commit().map_err(failed)?;
            usize::try_from(later).map(Some).map_err(failed)
        })
    }

    fn loose(&mut self) -> Result<Vec<Document>, Error> {
        let sql = "SELECT document FROM
                       (SELECT document FROM chunks GROUP BY document HAVING count(*) > ?1) AS many
                   WHERE (SELECT sum(length(bytes)) FROM chunks
                          WHERE chunks.document = many.document) BETWEEN
                         (SELECT length(bytes) / 4 * 5 + 1 FROM chunks
                          WHERE chunks.document = many.document ORDER BY seq LIMIT 1) AND ?2";
        let most = [LOOSE_CHUNKS, MAX_LOOSE_BYTES].map(|most| most as i64);
        let keys: Vec<String> = collect(&self.connection, sql, most, |row| row.get(0))?;
        Ok(keys.iter().filter_map(|key| Document::parse(key)).collect())
    }

    fn write_indexed(&mut self, writes: &[Write], index: &[IndexWrite]) -> Result<(), Error> {
        let mut changes = self.watched().then(Touched::new);
        let transaction = self.writing()?.savepoint().map_err(failed)?;
        write_chunks(&transaction, writes, &mut changes)?;
        write_index(&transaction, index)?;
        if let Some(changes) = &mut changes {
            changes.extend(search::tables(index));
        }
        transaction.commit().map_err(failed)?;
        if let Some(changes) = changes {
            self.note(changes);
        }
        Ok(())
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

    fn newest_of(
        &mut self,
        documents: &[Document],
        before: &ActionId,
    ) -> Result<Vec<(Document, Action)>, Error> {
        let db = &self.connection;
        let end = seq_of(db, before)?.ok_or(Error::NotFound)?;
        let mut changing = Vec::new();
        for document in documents {
            let mut seqs = Changing::newest_first(db, std::slice::from_ref(document), end, 1);
            if let Some(newest) = seqs.next().transpose()? {
                changing.push((newest, document, seqs));
            }
        }
        changing.sort_unstable_by_key(|(newest, ..)| *newest);
        let mut records = Records::of(db);
        let mut found = Vec::new();
        for (newest, document, older) in changing {
            for seq in std::iter::once(Ok(newest)).chain(older) {
                let record = records.at(seq?)?;
                if let Some(action) = record.map_or(Ok(None), |record| read(&record, false))? {
                    found.push((document.clone(), action));
                    break;
                }
            }
        }
        Ok(found)
    }

    fn action(&mut self, id: &ActionId) -> Result<Option<Action>, Error> {
        action_of(&self.connection, id)
    }

    fn actions(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        let mut seqs = seqs_named(&self.connection, ids)?;
        seqs.sort_unstable_by_key(|seq| Reverse(*seq));
        seqs.dedup();
        actions_at(
            &self.connection,
            seqs.into_iter().map(Ok),
            usize::MAX,
            false,
        )
    }

    fn targeting(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        targeting(&self.connection, ids)
    }

    fn review_ids(&mut self) -> Result<Vec<ActionId>, Error> {
        let sql = "SELECT action FROM reviews WHERE hidden = 0 ORDER BY seq DESC";
        let ids: Vec<String> = collect(&self.connection, sql, [], |row| row.get(0))?;
        Ok(ids.iter().filter_map(|id| ActionId::parse(id)).collect())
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
        let Some(oldest) = seqs_named(&self.connection, actions)?.into_iter().min() else {
            return Ok(false);
        };
        let mut unreadable = false;
        newest_first(&self.connection, i64::MAX, |seq, record| {
            unreadable |= seq > oldest && serde_json::from_str::<Action>(record).is_err();
            Ok(seq > oldest && !unreadable)
        })?;
        Ok(unreadable)
    }

    fn put_part(&mut self, upload: &str, index: u64, bytes: &[u8]) -> Result<(), Error> {
        if index == 1 {
            std::fs::write(&self.room, vec![1; UPLOAD_ROOM]).map_err(failed)?;
        }
        execute(
            self.writing()?,
            "INSERT INTO parts (upload, idx, bytes) VALUES (?1, ?2, ?3)",
            params![upload, i64::try_from(index).map_err(failed)?, bytes],
        )?;
        self.uploading.insert(upload.to_owned());
        Ok(())
    }

    fn finish_upload(
        &mut self,
        upload: &str,
        attachment: &AttachmentId,
        size: u64,
        parts: u64,
    ) -> Result<(), Error> {
        let transaction = self.writing()?.savepoint().map_err(failed)?;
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

        execute(
            &transaction,
            "INSERT OR IGNORE INTO attachments (id, upload, size) VALUES (?1, ?2, ?3)",
            params![
                attachment.as_str(),
                upload,
                i64::try_from(size).map_err(failed)?
            ],
        )?;
        transaction.commit().map_err(failed)?;
        self.end_upload(upload);
        self.note([Document::Workspace]);
        Ok(())
    }

    fn forget(&mut self, attachment: &AttachmentId) -> Result<(), Error> {
        forget(self.writing()?, attachment)?;
        self.note([Document::Workspace]);
        Ok(())
    }

    fn discard_upload(&mut self, upload: &str) -> Result<(), Error> {
        self.logged |= self.end_upload(upload);
        self.writing().map(drop)
    }

    fn attachment_size(&mut self, attachment: &AttachmentId) -> Result<Option<u64>, Error> {
        let sql = "SELECT size FROM attachments WHERE id = ?1";
        lookup::<i64>(&self.connection, sql, [attachment.as_str()])?
            .map(|n| u64::try_from(n).map_err(failed))
            .transpose()
    }

    fn part(&mut self, attachment: &AttachmentId, index: u64) -> Result<Option<Vec<u8>>, Error> {
        lookup(
            &self.connection,
            "SELECT parts.bytes FROM attachments JOIN parts
              ON parts.upload = attachments.upload AND parts.idx = ?2 WHERE attachments.id = ?1",
            params![attachment.as_str(), index as i64],
        )
    }

    fn remembered(&mut self, key: &str) -> Result<Option<String>, Error> {
        let sql = "SELECT value FROM device WHERE key = ?1";
        lookup(&self.connection, sql, [key])
    }

    fn remembered_under(&mut self, prefix: &str) -> Result<Vec<(String, String)>, Error> {
        let sql = "SELECT key, value FROM device
                   WHERE instr(key, ?1) = 1 ORDER BY rowid";
        collect(&self.connection, sql, [prefix], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
    }

    fn remember(&mut self, key: &str, value: Option<&str>, most: usize) -> Result<(), Error> {
        let tx = self.writing()?.savepoint().map_err(failed)?;
        remember(&tx, key, value, most)?;
        tx.commit().map_err(failed)
    }

    fn kept(&mut self, kind: KeptKind, id: &str) -> Result<Option<String>, Error> {
        kept(&self.connection, kind, id)
    }

    fn kept_under(&mut self, kind: KeptKind, prefix: &str) -> Result<Vec<(String, String)>, Error> {
        let sql = "SELECT id, value FROM kept
                   WHERE kind = ?1 AND id >= ?2 AND id < ?2 || char(0x10FFFF) ORDER BY rowid";
        collect(&self.connection, sql, [kind.word(), prefix], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
    }

    fn keeps_under(&mut self, kind: KeptKind, prefix: &str) -> Result<bool, Error> {
        let sql = "SELECT EXISTS (SELECT 1 FROM kept
                   WHERE kind = ?1 AND id >= ?2 AND id < ?2 || char(0x10FFFF))";
        scalar(&self.connection, sql, [kind.word(), prefix]).map_err(failed)
    }

    fn source_path(&mut self, source: &SourceId) -> Result<Option<String>, Error> {
        let sql = "SELECT path FROM source_paths WHERE source = ?1";
        lookup(&self.connection, sql, [source.as_str()])
    }

    fn locate(&mut self, source: &SourceId, path: &str) -> Result<(), Error> {
        let sql = "INSERT INTO source_paths (source, path) VALUES (?1, ?2)
                   ON CONFLICT (source) DO UPDATE SET path = excluded.path";
        execute(self.writing()?, sql, [source.as_str(), path])?;
        self.note([Document::Workspace]);
        Ok(())
    }

    fn read_through(&mut self, source: &SourceId) -> Result<Option<String>, Error> {
        let sql = "SELECT host FROM source_hosts WHERE source = ?1";
        lookup(&self.connection, sql, [source.as_str()])
    }

    fn set_read_through(&mut self, source: &SourceId, host: Option<&str>) -> Result<(), Error> {
        let db = self.writing()?;
        match host {
            Some(host) => execute(
                db,
                "INSERT INTO source_hosts (source, host) VALUES (?1, ?2)
                 ON CONFLICT (source) DO UPDATE SET host = excluded.host",
                [source.as_str(), host],
            ),
            None => execute(
                db,
                "DELETE FROM source_hosts WHERE source = ?1",
                [source.as_str()],
            ),
        }?;
        self.note([Document::Workspace]);
        Ok(())
    }

    fn index(&mut self, writes: &[IndexWrite], version: Option<u32>) -> Result<(), Error> {
        let tx = self.writing()?.savepoint().map_err(failed)?;
        write_index(&tx, writes)?;
        if let Some(version) = version {
            execute(
                &tx,
                "INSERT INTO search_version (one, version) VALUES (1, ?1)
                          ON CONFLICT (one) DO UPDATE SET version = excluded.version",
                [version],
            )?;
        }
        tx.commit().map_err(failed)?;
        self.note([Document::Workspace]);
        Ok(())
    }

    fn index_version(&mut self) -> Result<u32, Error> {
        Ok(lookup(&self.connection, "SELECT version FROM search_version", [])?.unwrap_or(0))
    }

    fn indexed(&mut self, found: Found, id: &str) -> Result<Vec<(String, String)>, Error> {
        search::indexed(&self.connection, found, id)
    }

    fn indexed_of(&mut self, found: Found) -> Result<Vec<(String, Option<PageId>)>, Error> {
        let sql = "SELECT search_rows.id, search.page FROM search_rows
                   JOIN search ON search.rowid = search_rows.row WHERE search_rows.found = ?1";
        collect(&self.connection, sql, [found.word()], |row| {
            let page: Option<String> = row.get(1)?;
            Ok((row.get(0)?, page.as_deref().and_then(PageId::parse)))
        })
    }

    fn matched(
        &mut self,
        words: &[String],
        kinds: &[Found],
        limit: usize,
    ) -> Result<Vec<(Found, IndexMatch)>, Error> {
        search::matched(&self.connection, words, kinds, limit)
    }

    fn every_match(&mut self, words: &[String], found: Found) -> Result<Vec<IndexMatch>, Error> {
        search::every_match(&self.connection, words, found)
    }

    fn excerpt(
        &mut self,
        words: &[String],
        found: Found,
        texts: &[(String, String)],
    ) -> Result<Option<String>, Error> {
        let excerpts = match &mut self.excerpts {
            Some(excerpts) => excerpts,
            none => none.insert(Box::new(search::excerpts(&self.connection)?)),
        };
        search::excerpt(excerpts, words, found, texts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn leftover_parts_neither_stop_opening_nor_outlast_an_interrupted_tidy() {
        let home = std::path::PathBuf::from(std::env::var_os("WATERSHED_TEST_USER_HOME").unwrap());
        let path = home.join("interrupted.db");
        let open = || Sqlite::open(&path, &[7; 32]).unwrap();
        let left =
            |db: &Sqlite| scalar::<i64>(&db.connection, "SELECT count(*) FROM parts", []).unwrap();
        let mut db = liquid_core::Workspace::create(liquid_core::PersonId::new("observer"), open())
            .unwrap()
            .into_store();
        let part = vec![1; liquid_core::PART];
        for i in 0..8 {
            db.put_part("lost", i, &part).unwrap();
        }
        db.connection
            .execute_batch("PRAGMA max_page_count = 1")
            .unwrap();
        assert!(matches!(
            db.put_part("lost", 8, &part),
            Err(Error::Storage(_))
        ));
        drop(db);
        let room = path.with_extension("db-room");
        assert!(room.exists());
        let mut db = liquid_core::Workspace::open(open()).unwrap().into_store();
        assert!(!room.exists());
        assert_eq!(left(&db), 8);
        assert!(db.tidy().unwrap());
        assert!((1..8).contains(&left(&db)));
        drop(db);
        let mut db = open();
        while db.tidy().unwrap() {}
        assert_eq!(left(&db), 0);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_large_file_is_forgotten_in_little_space_beside_running_uploads() {
        let home = std::path::PathBuf::from(std::env::var_os("WATERSHED_TEST_USER_HOME").unwrap());
        let path = home.join("forgotten.db");
        let mut db = Sqlite::open(&path, &[7; 32]).unwrap();
        let id = AttachmentId::parse(&"a".repeat(64)).unwrap();
        let part = vec![1; liquid_core::PART];
        for i in 0..8 {
            db.put_part("large", i, &part).unwrap();
        }
        db.finish_upload("large", &id, 8 << 20, 8).unwrap();
        db.put_part("first", 0, b"a").unwrap();
        db.put_part("second", 0, b"b").unwrap();
        db.clear_log().unwrap();
        db.connection
            .execute_batch("PRAGMA max_page_count = 1")
            .unwrap();
        db.forget(&id).unwrap();
        assert_eq!(db.part(&id, 0).unwrap(), None);
        let log = path.with_extension("db-wal");
        let small = || assert!(std::fs::metadata(&log).unwrap().len() < 4 << 20);
        small();
        while db.tidy().unwrap() {
            small();
        }
        for (upload, digit) in [("first", "b"), ("second", "c")] {
            let file = AttachmentId::parse(&digit.repeat(64)).unwrap();
            db.put_part(upload, 1, b"x").unwrap();
            db.finish_upload(upload, &file, 2, 2).unwrap();
        }
        assert_eq!(
            scalar::<i64>(&db.connection, "SELECT count(*) FROM parts", []).unwrap(),
            4
        );
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_log_that_cannot_be_cleared_is_an_error_until_it_can() {
        let home = std::path::PathBuf::from(std::env::var_os("WATERSHED_TEST_USER_HOME").unwrap());
        let path = home.join("held-log.db");
        let mut store = Sqlite::open(&path, &[7; 32]).unwrap();
        store.remember("draft", Some("held"), 1).unwrap();
        let log = || std::fs::metadata(path.with_extension("db-wal")).map_or(0, |log| log.len());
        store.connection.execute_batch("BEGIN").unwrap();
        store.remembered("draft").unwrap();
        assert!(matches!(store.clear_log(), Err(Error::Storage(_))));
        assert!(log() > 0);
        store.connection.execute_batch("COMMIT").unwrap();
        store.clear_log().unwrap();
        assert_eq!(log(), 0);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_trial_the_disk_ended_fails_as_a_whole() {
        let home = std::path::PathBuf::from(std::env::var_os("WATERSHED_TEST_USER_HOME").unwrap());
        for keeps in [true, false] {
            let path = home.join(format!("full-disk-{keeps}.db"));
            let mut store = Sqlite::open(&path, &[7; 32]).unwrap();
            store.remember("draft", Some("before"), 1).unwrap();
            let pages = |store: &Sqlite, most: i64| -> i64 {
                let sql = format!("PRAGMA max_page_count = {most}");
                scalar(&store.connection, &sql, []).unwrap()
            };
            let most = pages(&store, 0);
            store.begin_trial().unwrap();
            store.remember("draft", Some("first"), 1).unwrap();
            pages(&store, 1);
            store.put_part("file", 0, &[1; 1 << 20]).unwrap_err();
            assert!(store.connection.is_autocommit(), "it took all back");
            pages(&store, most);
            type Step = fn(&mut Sqlite) -> Result<(), Error>;
            let writes: [Step; 6] = [
                |store| store.remember("draft", Some("later"), 1),
                |store| store.put_part("file", 0, b"later"),
                |store| store.write_indexed(&[], &[]),
                |store| store.index(&[], Some(9)),
                |store| store.discard_upload("file"),
                |store| store.tidy().map(drop),
            ];
            for write in writes {
                assert!(matches!(write(&mut store), Err(Error::Storage(_))));
            }
            assert!(matches!(store.end_trial(keeps), Err(Error::Storage(_))));
            assert_eq!(store.remembered("draft").unwrap().unwrap(), "before");
            store.remember("draft", Some("after"), 1).unwrap();
            assert_eq!(store.remembered("draft").unwrap().unwrap(), "after");
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn a_large_trial_leaves_nothing_in_the_log() {
        let home = std::path::PathBuf::from(std::env::var_os("WATERSHED_TEST_USER_HOME").unwrap());
        let path = home.join("large-trial.db");
        let mut store = Sqlite::open(&path, &[7; 32]).unwrap();
        let log = || std::fs::metadata(path.with_extension("db-wal")).map_or(0, |log| log.len());
        let spills = |store: &Sqlite| -> i64 {
            scalar(&store.connection, "PRAGMA cache_spill", []).unwrap()
        };
        let (before, usual) = (log(), spills(&store));
        assert!(usual > 0);
        for keeps in [false, true] {
            store.begin_trial().unwrap();
            for part in 0..16 {
                store.put_part("file", part, &[1; 1 << 20]).unwrap();
            }
            assert_eq!(log(), before);
            store.end_trial(keeps).unwrap();
            assert_eq!(log() > before, keeps);
            assert_eq!(spills(&store), usual);
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn commits_reach_the_disk_again_after_a_step_that_fails() {
        let home = std::path::PathBuf::from(std::env::var_os("WATERSHED_TEST_USER_HOME").unwrap());
        let mut store = Sqlite::open(&home.join("flushed.db"), &[7; 32]).unwrap();
        let full = |store: &Sqlite| -> [i64; 2] {
            let db = &store.connection;
            ["synchronous", "wal_autocheckpoint"]
                .map(|name| scalar(db, &format!("PRAGMA {name}"), []).unwrap())
        };
        assert_eq!(full(&store), [2, 1000]);
        store.tidy().unwrap();
        assert_eq!(full(&store), [2, 1000]);
        store.connection.execute_batch("DROP TABLE packs").unwrap();
        store.tidy().unwrap_err();
        assert_eq!(full(&store), [2, 1000]);
    }
}
