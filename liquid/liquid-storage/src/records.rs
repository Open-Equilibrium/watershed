use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Read as _, Write as _};

use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use liquid_core::{Action, ActionId, Document, Error};
use rusqlite::{Connection, params};

use crate::{collect, execute, failed, lookup};

pub(crate) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS packs (first INTEGER PRIMARY KEY, last INTEGER NOT NULL,
                                      size INTEGER NOT NULL, records BLOB NOT NULL);
    CREATE TABLE IF NOT EXISTS packed_actions (id BLOB PRIMARY KEY, seq INTEGER NOT NULL)
        WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS documents (number INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE);
    CREATE TABLE IF NOT EXISTS packed_documents (document INTEGER NOT NULL, seq INTEGER NOT NULL,
                                                 PRIMARY KEY (document, seq)) WITHOUT ROWID;
";

const LOOSE: i64 = 256;

const PACK: i64 = 256;

const PACK_BYTES: i64 = 256 * 1024;

const MOST_UNPACKED: usize = 1024 * 1024;

const BATCH: usize = 256;

fn half(digit: u8) -> Option<u8> {
    char::from(digit)
        .to_digit(16)
        .and_then(|value| u8::try_from(value).ok())
}

fn bytes_of(id: &ActionId) -> Option<Vec<u8>> {
    id.as_str()
        .as_bytes()
        .chunks(2)
        .map(|pair| Some(half(pair[0])? << 4 | half(*pair.get(1)?)?))
        .collect()
}

struct Pack {
    first: i64,
    lines: Vec<(i64, String)>,
}

impl Pack {
    fn read(first: i64, size: i64, bytes: &[u8]) -> Result<Self, Error> {
        let size = usize::try_from(size)
            .ok()
            .filter(|size| *size <= MOST_UNPACKED)
            .ok_or_else(|| failed("a pack of Actions is larger than Liquid writes them"))?;
        let mut text = String::with_capacity(size);
        ZlibDecoder::new(bytes)
            .take(size as u64 + 1)
            .read_to_string(&mut text)
            .map_err(failed)?;
        if text.len() != size {
            return Err(failed("a pack of Actions has not its stored size"));
        }
        let lines = text
            .lines()
            .map(|line| {
                let (seq, record) = line
                    .split_once(' ')
                    .ok_or_else(|| failed("a packed Action is cut off"))?;
                Ok((seq.parse().map_err(failed)?, record.to_owned()))
            })
            .collect::<Result<_, Error>>()?;
        Ok(Self { first, lines })
    }

    fn holding(db: &Connection, seq: i64) -> Result<Option<Self>, Error> {
        let sql = "SELECT first, size, records FROM packs WHERE first <= ?1 AND last >= ?1
                   ORDER BY first DESC LIMIT 1";
        let found: Vec<(i64, i64, Vec<u8>)> = collect(db, sql, [seq], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        let pack = found.into_iter().next();
        pack.map(|(first, size, bytes)| Self::read(first, size, &bytes))
            .transpose()
    }

    fn write(&self, db: &Connection, last: Option<i64>) -> Result<(), Error> {
        let mut text = String::new();
        for (seq, record) in &self.lines {
            text += &format!("{seq} {record}\n");
        }
        let mut packed = ZlibEncoder::new(Vec::new(), Compression::best());
        packed.write_all(text.as_bytes()).map_err(failed)?;
        let bytes = packed.finish().map_err(failed)?;
        let size = i64::try_from(text.len()).map_err(failed)?;
        if Self::read(self.first, size, &bytes)?.lines != self.lines {
            return Err(failed("packed Actions do not read back"));
        }
        if let Some(last) = last {
            let add = "INSERT INTO packs (first, last, size, records) VALUES (?1, ?2, ?3, ?4)";
            return execute(db, add, params![self.first, last, size, bytes]).map(drop);
        }
        let update = "UPDATE packs SET size = ?2, records = ?3 WHERE first = ?1";
        execute(db, update, params![self.first, size, bytes]).map(drop)
    }

    fn at(&self, seq: i64) -> Option<usize> {
        self.lines.binary_search_by_key(&seq, |(seq, _)| *seq).ok()
    }
}

pub(crate) struct Records<'read> {
    db: &'read Connection,
    open: Option<Pack>,
}

impl<'read> Records<'read> {
    pub(crate) fn of(db: &'read Connection) -> Self {
        Self { db, open: None }
    }

    pub(crate) fn at(&mut self, seq: i64) -> Result<Option<String>, Error> {
        let sql = "SELECT record FROM actions WHERE seq = ?1";
        if let Some(record) = lookup(self.db, sql, [seq])? {
            return Ok(Some(record));
        }
        if self.open.as_ref().is_none_or(|pack| pack.at(seq).is_none()) {
            self.open = Pack::holding(self.db, seq)?;
        }
        let record = |pack: &Pack| Some(pack.lines[pack.at(seq)?].1.clone());
        Ok(self.open.as_ref().and_then(record))
    }
}

pub(crate) fn seq_of(db: &Connection, id: &ActionId) -> Result<Option<i64>, Error> {
    let sql = "SELECT seq FROM actions WHERE id = ?1
               UNION ALL SELECT seq FROM packed_actions WHERE id = ?2";
    let found: Vec<i64> = collect(db, sql, params![id.as_str(), bytes_of(id)], |row| {
        row.get(0)
    })?;
    match found[..] {
        [] => Ok(None),
        [seq] => Ok(Some(seq)),
        _ => Err(failed("an Action is stored twice")),
    }
}

pub(crate) fn add(db: &Connection, action: &Action) -> Result<i64, Error> {
    if seq_of(db, &action.id)?.is_some() {
        return Err(failed("an Action with this id is stored already"));
    }
    let record = serde_json::to_string(action).map_err(failed)?;
    let add = "INSERT INTO actions (id, record) VALUES (?1, ?2)";
    execute(db, add, params![action.id.as_str(), record])?;
    let seq = db.last_insert_rowid();
    index_documents(db, seq, action)?;
    Ok(seq)
}

pub(crate) fn redact(db: &Connection, redacted: &[Action]) -> Result<Vec<i64>, Error> {
    let mut packed = BTreeMap::new();
    let mut seqs = Vec::new();
    for action in redacted {
        let seq = seq_of(db, &action.id)?.ok_or(Error::NotFound)?;
        seqs.push(seq);
        let record = serde_json::to_string(action).map_err(failed)?;
        let update = "UPDATE actions SET record = ?2 WHERE seq = ?1";
        if execute(db, update, params![seq, record])? == 0 {
            packed.insert(seq, (action, record));
            continue;
        }
        execute(db, "DELETE FROM action_documents WHERE seq = ?1", [seq])?;
        index_documents(db, seq, action)?;
    }
    redact_packed(db, packed)?;
    Ok(seqs)
}

fn redact_packed(db: &Connection, redacted: BTreeMap<i64, (&Action, String)>) -> Result<(), Error> {
    let mut open: Option<Pack> = None;
    for (seq, (action, record)) in redacted {
        if open.as_ref().is_none_or(|pack| pack.at(seq).is_none())
            && let Some(done) = std::mem::replace(&mut open, Pack::holding(db, seq)?)
        {
            done.write(db, None)?;
        }
        let line = open.as_mut().and_then(|pack| {
            let at = pack.at(seq)?;
            Some(&mut pack.lines[at].1)
        });
        let line = line.ok_or_else(|| failed("a packed Action is missing"))?;
        let old: Action = serde_json::from_str(line).map_err(failed)?;
        for (document, _) in &old.changes {
            let gone = "DELETE FROM packed_documents WHERE document = ?1 AND seq = ?2";
            execute(db, gone, params![number_of(db, document)?, seq])?;
        }
        *line = record;
        index_packed(db, seq, action)?;
    }
    open.map_or(Ok(()), |pack| pack.write(db, None))
}

pub(crate) fn index_documents(db: &Connection, seq: i64, action: &Action) -> Result<(), Error> {
    let documents: BTreeSet<_> = action.changes.iter().map(|(doc, _)| doc.key()).collect();
    let insert = "INSERT INTO action_documents (seq, document) VALUES (?1, ?2)";
    for document in documents {
        execute(db, insert, params![seq, document])?;
    }
    Ok(())
}

fn index_packed(db: &Connection, seq: i64, action: &Action) -> Result<(), Error> {
    let add = "INSERT OR IGNORE INTO packed_documents (document, seq) VALUES (?1, ?2)";
    for (document, _) in &action.changes {
        execute(db, add, params![number_of(db, document)?, seq])?;
    }
    Ok(())
}

fn number_of(db: &Connection, document: &Document) -> Result<i64, Error> {
    let key = document.key();
    let known = "SELECT number FROM documents WHERE key = ?1";
    if let Some(number) = lookup(db, known, [&key])? {
        return Ok(number);
    }
    execute(db, "INSERT INTO documents (key) VALUES (?1)", [&key])?;
    Ok(db.last_insert_rowid())
}

pub(crate) fn pack_next(db: &Connection) -> Result<bool, Error> {
    let sql = "SELECT seq, id, octet_length(record) FROM actions
               WHERE seq > coalesce((SELECT last FROM packs ORDER BY first DESC LIMIT 1), 0)
                 AND seq < (SELECT seq FROM actions ORDER BY seq DESC LIMIT 1 OFFSET ?1)
                 AND EXISTS (SELECT 1 FROM action_documents WHERE seq = actions.seq)
               ORDER BY seq LIMIT ?2";
    let mut loose: Vec<(i64, String, i64)> = collect(db, sql, [LOOSE - 1, PACK], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })?;
    let scanned = loose.len();
    let mut bytes = 0;
    let fits = loose.iter().take_while(|(_, _, size)| {
        bytes += if *size > PACK_BYTES { 0 } else { *size };
        bytes <= PACK_BYTES
    });
    let fits = fits.count();
    if fits == scanned && (scanned as i64) < PACK {
        return Ok(false);
    }
    loose.truncate(fits);
    let mut pack = Pack {
        first: loose[0].0,
        lines: Vec::new(),
    };
    let last = loose[fits - 1].0;
    for (seq, id, size) in loose {
        if size > PACK_BYTES {
            continue;
        }
        let record = "SELECT record FROM actions WHERE seq = ?1";
        let record: String = lookup(db, record, [seq])?.ok_or(Error::NotFound)?;
        let (Ok(action), Some(id)) = (
            serde_json::from_str::<Action>(&record),
            ActionId::parse(&id).and_then(|id| bytes_of(&id)),
        ) else {
            continue;
        };
        if record.contains('\n') {
            continue;
        }
        execute(db, "DELETE FROM action_documents WHERE seq = ?1", [seq])?;
        execute(db, "DELETE FROM actions WHERE seq = ?1", [seq])?;
        index_packed(db, seq, &action)?;
        let known = "INSERT INTO packed_actions (id, seq) VALUES (?1, ?2)";
        execute(db, known, params![id, seq])?;
        pack.lines.push((seq, record));
    }
    pack.write(db, Some(last))?;
    Ok(true)
}

pub(crate) fn newest_first(
    db: &Connection,
    before: i64,
    mut visit: impl FnMut(i64, &str) -> Result<bool, Error>,
) -> Result<(), Error> {
    let mut loose = db
        .prepare_cached("SELECT seq, record FROM actions WHERE seq < ?1 ORDER BY seq DESC")
        .map_err(failed)?;
    let mut loose = loose.query([before]).map_err(failed)?;
    let mut next = || -> Result<Option<(i64, String)>, Error> {
        let row = loose.next().map_err(failed)?;
        row.map(|row| Ok((row.get(0).map_err(failed)?, row.get(1).map_err(failed)?)))
            .transpose()
    };
    let mut packs = db
        .prepare_cached(
            "SELECT first, last, size, records FROM packs WHERE first < ?1 ORDER BY first DESC",
        )
        .map_err(failed)?;
    let mut packs = packs.query([before]).map_err(failed)?;
    let mut waiting = next()?;
    while let Some(row) = packs.next().map_err(failed)? {
        let last: i64 = row.get(1).map_err(failed)?;
        while let Some((seq, record)) = waiting.take_if(|(seq, _)| *seq > last) {
            if !visit(seq, &record)? {
                return Ok(());
            }
            waiting = next()?;
        }
        let bytes: Vec<u8> = row.get(3).map_err(failed)?;
        let [first, size] = [row.get(0), row.get(2)].map(|number| number.map_err(failed));
        let pack = Pack::read(first?, size?, &bytes)?;
        for (at, packed) in pack.lines.iter().rev() {
            while let Some((seq, record)) = waiting.take_if(|(seq, _)| *seq > *at) {
                if !visit(seq, &record)? {
                    return Ok(());
                }
                waiting = next()?;
            }
            if *at < before && !visit(*at, packed)? {
                return Ok(());
            }
        }
    }
    while let Some((seq, record)) = waiting {
        if !visit(seq, &record)? {
            return Ok(());
        }
        waiting = next()?;
    }
    Ok(())
}

pub(crate) struct Changing<'read> {
    db: &'read Connection,
    documents: Vec<String>,
    before: i64,
    batch: usize,
    found: VecDeque<i64>,
    more: bool,
}

impl<'read> Changing<'read> {
    pub(crate) fn newest_first(
        db: &'read Connection,
        documents: &[Document],
        before: i64,
        limit: usize,
    ) -> Self {
        Self {
            db,
            documents: documents.iter().map(Document::key).collect(),
            before,
            batch: limit.clamp(1, BATCH),
            found: VecDeque::new(),
            more: true,
        }
    }

    fn read(&mut self) -> Result<(), Error> {
        let mut newest = BTreeSet::new();
        let mut floor = 0;
        let most = i64::try_from(self.batch).map_err(failed)?;
        for document in &self.documents {
            for sql in [
                "SELECT seq FROM action_documents
                 WHERE document = ?1 AND seq < ?2 AND seq > ?3 ORDER BY seq DESC LIMIT ?4",
                "SELECT seq FROM packed_documents
                 WHERE document = (SELECT number FROM documents WHERE key = ?1)
                   AND seq < ?2 AND seq > ?3 ORDER BY seq DESC LIMIT ?4",
            ] {
                let values = params![document, self.before, floor, most];
                let seqs: Vec<i64> = collect(self.db, sql, values, |row| row.get(0))?;
                newest.extend(seqs);
                while newest.len() > self.batch {
                    newest.pop_first();
                }
                if newest.len() == self.batch {
                    floor = newest.first().copied().unwrap_or(floor);
                }
            }
        }
        self.more = newest.len() == self.batch;
        self.before = newest.first().copied().unwrap_or(0);
        self.batch = self.batch.saturating_mul(2).min(i64::MAX as usize);
        self.found = newest.into_iter().rev().collect();
        Ok(())
    }
}

impl Iterator for Changing<'_> {
    type Item = Result<i64, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.found.is_empty()
            && std::mem::take(&mut self.more)
            && let Err(error) = self.read()
        {
            return Some(Err(error));
        }
        self.found.pop_front().map(Ok)
    }
}
