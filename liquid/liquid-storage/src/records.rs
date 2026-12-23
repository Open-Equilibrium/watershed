use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};

use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use liquid_core::{Action, ActionId, Document, Error};
use rusqlite::{Connection, params};

use crate::{collect, execute, failed, listed, lookup};

pub(crate) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS packs (first INTEGER PRIMARY KEY, last INTEGER NOT NULL,
                                      records BLOB NOT NULL);
    CREATE TABLE IF NOT EXISTS packed_actions (id BLOB PRIMARY KEY, seq INTEGER NOT NULL)
        WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS documents (number INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE);
    CREATE TABLE IF NOT EXISTS packed_documents (document INTEGER NOT NULL, seq INTEGER NOT NULL,
                                                 PRIMARY KEY (document, seq)) WITHOUT ROWID;
";

pub(crate) const PACK: usize = 256;

pub(crate) const LOOSE: usize = 256;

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
    fn read(first: i64, bytes: &[u8]) -> Result<Self, Error> {
        let mut text = String::new();
        ZlibDecoder::new(bytes)
            .read_to_string(&mut text)
            .map_err(failed)?;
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

    fn bytes(&self) -> Result<Vec<u8>, Error> {
        let mut packed = ZlibEncoder::new(Vec::new(), Compression::best());
        for (seq, record) in &self.lines {
            writeln!(packed, "{seq} {record}").map_err(failed)?;
        }
        packed.finish().map_err(failed)
    }

    fn at(&self, seq: i64) -> Option<usize> {
        self.lines.binary_search_by_key(&seq, |(seq, _)| *seq).ok()
    }
}

#[derive(Default)]
pub(crate) struct Records {
    open: Option<Pack>,
}

impl Records {
    pub(crate) fn at(&mut self, db: &Connection, seq: i64) -> Result<Option<String>, Error> {
        let sql = "SELECT record FROM actions WHERE seq = ?1";
        if let Some(record) = lookup(db, sql, [seq])? {
            return Ok(Some(record));
        }
        let held = self
            .open
            .as_ref()
            .and_then(|pack| Some((pack, pack.at(seq)?)));
        if let Some((pack, at)) = held {
            return Ok(Some(pack.lines[at].1.clone()));
        }
        let Some(pack) = pack_of(db, seq)? else {
            return Ok(None);
        };
        let record = pack.at(seq).map(|at| pack.lines[at].1.clone());
        self.open = Some(pack);
        Ok(record)
    }
}

fn pack_of(db: &Connection, seq: i64) -> Result<Option<Pack>, Error> {
    let sql = "SELECT first, records FROM packs WHERE first <= ?1 AND last >= ?1
               ORDER BY first DESC LIMIT 1";
    let found: Vec<(i64, Vec<u8>)> = collect(db, sql, [seq], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let pack = found.into_iter().next();
    pack.map(|(first, bytes)| Pack::read(first, &bytes))
        .transpose()
}

pub(crate) fn seq_of(db: &Connection, id: &ActionId) -> Result<Option<i64>, Error> {
    let loose = "SELECT seq FROM actions WHERE id = ?1";
    if let Some(seq) = lookup(db, loose, [id.as_str()])? {
        return Ok(Some(seq));
    }
    let packed = "SELECT seq FROM packed_actions WHERE id = ?1";
    bytes_of(id).map_or(Ok(None), |id| lookup(db, packed, [id]))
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
            "SELECT first, last, records FROM packs WHERE first < ?1 ORDER BY first DESC",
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
        let bytes: Vec<u8> = row.get(2).map_err(failed)?;
        let pack = Pack::read(row.get(0).map_err(failed)?, &bytes)?;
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

fn number_of(db: &Connection, document: &str) -> Result<i64, Error> {
    let known = "SELECT number FROM documents WHERE key = ?1";
    if let Some(number) = lookup(db, known, [document])? {
        return Ok(number);
    }
    execute(db, "INSERT INTO documents (key) VALUES (?1)", [document])?;
    Ok(db.last_insert_rowid())
}

fn number_documents(db: &Connection, seq: i64, action: &Action) -> Result<(), Error> {
    let add = "INSERT OR IGNORE INTO packed_documents (document, seq) VALUES (?1, ?2)";
    for (document, _) in &action.changes {
        execute(db, add, params![number_of(db, &document.key())?, seq])?;
    }
    Ok(())
}

pub(crate) fn pack_next(db: &Connection) -> Result<bool, Error> {
    let sql = "SELECT seq, id, record FROM actions
               WHERE seq > coalesce((SELECT max(last) FROM packs), 0)
                 AND seq < (SELECT seq FROM actions ORDER BY seq DESC LIMIT 1 OFFSET ?1)
                 AND EXISTS (SELECT 1 FROM action_documents WHERE seq = actions.seq)
               ORDER BY seq LIMIT ?2";
    let most = |most: usize| i64::try_from(most).map_err(failed);
    let loose: Vec<(i64, String, String)> =
        collect(db, sql, [most(LOOSE - 1)?, most(PACK)?], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    if loose.len() < PACK {
        return Ok(false);
    }
    let mut pack = Pack {
        first: loose[0].0,
        lines: Vec::new(),
    };
    let last = loose[loose.len() - 1].0;
    for (seq, id, record) in loose {
        let (Ok(action), Some(id)) = (
            serde_json::from_str::<Action>(&record),
            ActionId::parse(&id).and_then(|id| bytes_of(&id)),
        ) else {
            continue;
        };
        if record.contains('\n') {
            continue;
        }
        number_documents(db, seq, &action)?;
        let known = "INSERT INTO packed_actions (id, seq) VALUES (?1, ?2)";
        execute(db, known, params![id, seq])?;
        execute(db, "DELETE FROM action_documents WHERE seq = ?1", [seq])?;
        execute(db, "DELETE FROM actions WHERE seq = ?1", [seq])?;
        pack.lines.push((seq, record));
    }
    let bytes = pack.bytes()?;
    if Pack::read(pack.first, &bytes)?.lines != pack.lines {
        return Err(failed("packed Actions do not read back"));
    }
    let add = "INSERT INTO packs (first, last, records) VALUES (?1, ?2, ?3)";
    execute(db, add, params![pack.first, last, bytes])?;
    Ok(true)
}

pub(crate) fn redact_packed(
    db: &Connection,
    redacted: &BTreeMap<i64, &Action>,
) -> Result<(), Error> {
    let mut open: Option<Pack> = None;
    let write = |pack: Pack| {
        let update = "UPDATE packs SET records = ?2 WHERE first = ?1";
        execute(db, update, params![pack.first, pack.bytes()?])
    };
    for (seq, action) in redacted {
        if open.as_ref().is_none_or(|pack| pack.at(*seq).is_none())
            && let Some(done) = std::mem::replace(&mut open, pack_of(db, *seq)?)
        {
            write(done)?;
        }
        let Some((pack, at)) = open.as_mut().and_then(|pack| {
            let at = pack.at(*seq)?;
            Some((pack, at))
        }) else {
            return Err(failed("a packed Action is missing"));
        };
        let line = &mut pack.lines[at].1;
        let old: Action = serde_json::from_str(line).map_err(failed)?;
        for (document, _) in &old.changes {
            let gone = "DELETE FROM packed_documents WHERE document = ?1 AND seq = ?2";
            execute(db, gone, params![number_of(db, &document.key())?, seq])?;
        }
        *line = serde_json::to_string(action).map_err(failed)?;
        number_documents(db, *seq, action)?;
    }
    open.map(write).transpose().map(drop)
}

pub(crate) fn seqs_of(
    db: &Connection,
    documents: &[Document],
    before: i64,
) -> Result<Vec<i64>, Error> {
    let sql = "SELECT seq FROM action_documents
               WHERE seq < ?1 AND document IN (SELECT value FROM json_each(?2))
               UNION
               SELECT packed_documents.seq FROM documents
               JOIN packed_documents ON packed_documents.document = documents.number
               WHERE packed_documents.seq < ?1
                 AND documents.key IN (SELECT value FROM json_each(?2))
               ORDER BY 1 DESC";
    let keys = listed(documents.iter().map(Document::key));
    collect(db, sql, params![before, keys], |row| row.get(0))
}
