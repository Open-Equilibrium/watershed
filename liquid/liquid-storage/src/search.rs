use liquid_core::{
    BlockId, Document, Error, Found, IndexMatch, IndexWrite, PageId, block_of, is_chunk_of,
};
use rusqlite::{Connection, params};
use std::collections::{BTreeMap, HashMap};

use crate::{collect, execute, failed, lookup, scalar};

struct Ranked {
    rank: f64,
    page: Option<String>,
    table: Option<String>,
}

pub(super) fn matched(
    db: &Connection,
    words: &[String],
    kinds: &[Found],
    limit: usize,
) -> Result<Vec<(Found, IndexMatch)>, Error> {
    let Some((first, rest)) = words.split_first() else {
        return Ok(Vec::new());
    };
    let mut matched = sections_with(db, first, kinds)?;
    for word in rest {
        if matched.is_empty() {
            return Ok(Vec::new());
        }
        let here = sections_with(db, word, kinds)?;
        matched.retain(|section, ranked| {
            let Some(more) = here.get(section) else {
                return false;
            };
            ranked.rank += more.rank;
            true
        });
    }
    let mut ranked: Vec<((usize, String), Ranked)> = matched.into_iter().collect();
    ranked.sort_unstable_by(|((a, one), left), ((b, other), right)| {
        let rank = || left.rank.total_cmp(&right.rank);
        a.cmp(b).then_with(rank).then_with(|| one.cmp(other))
    });
    let mut hits = Vec::new();
    for of_kind in ranked.chunk_by(|((a, _), _), ((b, _), _)| a == b) {
        for ((kind, id), Ranked { page, table, .. }) in of_kind.iter().take(limit) {
            let hit = IndexMatch {
                id: id.clone(),
                page: page.as_deref().and_then(PageId::parse),
                table: table.as_deref().and_then(BlockId::parse),
            };
            hits.push((kinds[*kind], hit));
        }
    }
    Ok(hits)
}

pub(super) fn every_match(
    db: &Connection,
    words: &[String],
    found: Found,
) -> Result<Vec<IndexMatch>, Error> {
    let sql = "SELECT id, page, held_by FROM search WHERE search MATCH ?1 AND found = ?2";
    let mut matched: Option<BTreeMap<String, IndexMatch>> = None;
    for word in words {
        let hits: Vec<IndexMatch> = collect(db, sql, params![prefix(word), found.word()], |r| {
            let (page, table): (Option<String>, Option<String>) = (r.get(1)?, r.get(2)?);
            Ok(IndexMatch {
                id: block_of(&r.get::<_, String>(0)?).to_owned(),
                page: page.as_deref().and_then(PageId::parse),
                table: table.as_deref().and_then(BlockId::parse),
            })
        })?;
        let mut here: BTreeMap<_, _> = hits.into_iter().map(|hit| (hit.id.clone(), hit)).collect();
        if let Some(earlier) = &matched {
            here.retain(|id, _| earlier.contains_key(id));
        }
        matched = Some(here);
    }
    Ok(matched.unwrap_or_default().into_values().collect())
}

pub(super) fn excerpts(db: &Connection) -> Result<Connection, Error> {
    let same: String = scalar(
        db,
        "SELECT sql FROM sqlite_schema WHERE name = 'search'",
        [],
    )
    .map_err(failed)?;
    let excerpts = Connection::open_in_memory().map_err(failed)?;
    excerpts.execute_batch(&same).map_err(failed)?;
    Ok(excerpts)
}

pub(super) fn excerpt(
    excerpts: &mut Connection,
    words: &[String],
    found: Found,
    texts: &[(String, String)],
) -> Result<Option<String>, Error> {
    let any = words
        .iter()
        .map(|word| prefix(word))
        .collect::<Vec<_>>()
        .join(" OR ");
    let excerpts = excerpts.transaction().map_err(failed)?;
    for (row, text) in texts {
        let add = "INSERT INTO search (found, id, text) VALUES (?1, ?2, ?3)";
        execute(&excerpts, add, params![found.word(), row, text])?;
    }
    let sql = "SELECT CASE WHEN found IN ('text', 'row', 'comment')
                     THEN snippet(search, 3, '', '', '…', 12) ELSE text END FROM search
                     WHERE search MATCH ?1
                     ORDER BY length(highlight(search, 3, char(1), '')) - length(text) DESC,
                       length(id), id LIMIT 1";
    lookup(&excerpts, sql, [any])
}

pub(super) fn indexed(
    db: &Connection,
    found: Found,
    id: &str,
) -> Result<Vec<(String, String)>, Error> {
    let sql = "SELECT search_rows.id, search.text FROM search_rows
               JOIN search ON search.rowid = search_rows.row
               WHERE search_rows.found = ?1 AND search_rows.id >= ?2 AND search_rows.id < ?3";
    let keys = [found.word(), id, &format!("{id}~")];
    let mut rows: Vec<(String, String)> = collect(db, sql, keys, |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.retain(|(row, _)| is_chunk_of(row, id));
    Ok(rows)
}

fn sections_with(
    connection: &Connection,
    word: &str,
    kinds: &[Found],
) -> Result<HashMap<(usize, String), Ranked>, Error> {
    let sql = "SELECT found, block, MIN(rank), page, held_by FROM (SELECT found,
               CASE WHEN instr(id, '#') > 0
               THEN substr(id, 1, instr(id, '#') - 1) ELSE id END AS block, rank, page, held_by
               FROM search WHERE search MATCH ?1 AND instr(?2, ' ' || found || ' '))
               GROUP BY found, block";
    let keys: Vec<&str> = kinds.iter().map(|kind| kind.word()).collect();
    let asked = format!(" {} ", keys.join(" "));
    collect(connection, sql, [prefix(word), asked], |r| {
        let found = r.get_ref(0)?.as_str()?;
        let kind = keys.iter().position(|key| *key == found);
        let ranked = Ranked {
            rank: r.get(2)?,
            page: r.get(3)?,
            table: r.get(4)?,
        };
        Ok(((kind.unwrap_or(keys.len()), r.get(1)?), ranked))
    })
}

fn prefix(word: &str) -> String {
    format!("\"{}\"*", word.replace('"', ""))
}

pub(super) fn write_index(db: &Connection, writes: &[IndexWrite]) -> Result<(), Error> {
    let select = "SELECT row FROM search_rows WHERE found = ?1 AND id = ?2";
    let add = "INSERT INTO search (found, id, page, text, held_by) VALUES (?1, ?2, ?3, ?4, ?5)";
    let link = "INSERT INTO search_rows (found, id, row) VALUES (?1, ?2, last_insert_rowid())";
    for group in
        writes.chunk_by(|a, b| a.found == b.found && a.entry.is_none() && b.entry.is_none())
    {
        if group.len() > 1 {
            let ids = crate::listed(group.iter().map(|one| one.id.as_str()));
            let keys = [group[0].found.word(), &ids];
            let remove = "DELETE FROM search WHERE rowid IN (SELECT row FROM search_rows
                WHERE found=?1 AND id IN (SELECT value FROM json_each(?2)))";
            execute(db, remove, keys)?;
            execute(
                db,
                "DELETE FROM search_rows WHERE found=?1 AND id IN (SELECT value FROM json_each(?2))",
                keys,
            )?;
            continue;
        }
        let write = &group[0];
        let key = [write.found.word(), write.id.as_str()];
        if let Some(row) = lookup::<i64>(db, select, key)? {
            if let Some(entry) = &write.entry {
                let page = entry.page.as_ref().map(PageId::as_str);
                let table = entry.table.as_ref().map(BlockId::as_str);
                let replace = "UPDATE search SET found=?1, id=?2, page=?3, text=?4, held_by=?5 WHERE rowid=?6";
                if execute(
                    db,
                    replace,
                    params![key[0], key[1], page, entry.text, table, row],
                )? != 0
                {
                    continue;
                }
            }
            execute(db, "DELETE FROM search WHERE rowid = ?1", [row])?;
            execute(
                db,
                "DELETE FROM search_rows WHERE found = ?1 AND id = ?2",
                key,
            )?;
        }
        if let Some(entry) = &write.entry {
            let page = entry.page.as_ref().map(PageId::as_str);
            let table = entry.table.as_ref().map(BlockId::as_str);
            execute(db, add, params![key[0], key[1], page, entry.text, table])?;
            execute(db, link, key)?;
        }
    }
    Ok(())
}

pub(super) fn tables(writes: &[IndexWrite]) -> impl Iterator<Item = Document> {
    let rows = writes.iter().filter(|write| write.found == Found::Row);
    rows.filter_map(|write| BlockId::parse(write.id.split_once('/')?.0))
        .map(Document::Table)
}
