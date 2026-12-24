use liquid_core::{BlockId, Error, Found, IndexMatch, IndexWrite, PageId, block_of};
use rusqlite::{Connection, params};
use std::collections::{BTreeMap, HashMap};

use crate::{collect, execute, failed, lookup};

struct Ranked {
    rank: f64,
    page: Option<String>,
    table: Option<String>,
}

pub(super) fn drop_older(db: &Connection) -> Result<(), Error> {
    let held = "SELECT COUNT(*) FROM pragma_table_info('search') WHERE name = 'held_by'";
    if lookup::<i64>(db, held, [])? == Some(0) {
        let drops = "DROP TABLE IF EXISTS search; DROP TABLE IF EXISTS search_rows;
                     DROP TABLE IF EXISTS search_version;";
        db.execute_batch(drops).map_err(failed)?;
    }
    Ok(())
}

pub(super) fn matched(
    db: &Connection,
    words: &[String],
    found: Found,
    limit: usize,
) -> Result<Vec<IndexMatch>, Error> {
    let Some((first, rest)) = words.split_first() else {
        return Ok(Vec::new());
    };
    let mut matched = sections_with(db, first, found)?;
    for word in rest {
        if matched.is_empty() {
            return Ok(Vec::new());
        }
        let here = sections_with(db, word, found)?;
        matched.retain(|block, ranked| {
            let Some(more) = here.get(block) else {
                return false;
            };
            ranked.rank += more.rank;
            true
        });
    }
    let mut ranked: Vec<(String, Ranked)> = matched.into_iter().collect();
    ranked.sort_by(|a, b| a.1.rank.total_cmp(&b.1.rank).then_with(|| a.0.cmp(&b.0)));
    let hits = ranked.into_iter().take(limit);
    Ok(hits
        .map(|(id, Ranked { page, table, .. })| IndexMatch {
            id,
            page: page.as_deref().and_then(PageId::parse),
            table: table.as_deref().and_then(BlockId::parse),
        })
        .collect())
}

pub(super) fn every_match(
    db: &Connection,
    words: &[String],
    found: Found,
) -> Result<Vec<IndexMatch>, Error> {
    let sql = "SELECT id, page, held_by FROM search WHERE search MATCH ?1 AND found = ?2";
    let mut matched: Option<BTreeMap<String, IndexMatch>> = None;
    for word in words {
        let hits: Vec<IndexMatch> = collect(db, sql, params![prefix(word), found.key()], |r| {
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

pub(super) fn matched_text(
    db: &Connection,
    words: &[String],
    found: Found,
    id: &str,
) -> Result<Option<String>, Error> {
    let any = words
        .iter()
        .map(|word| prefix(word))
        .collect::<Vec<_>>()
        .join(" OR ");
    let sql = "SELECT CASE WHEN found IN ('text', 'row', 'comment')
                     THEN snippet(search, 3, '', '', '…', 12) ELSE text END FROM search
                     WHERE search MATCH ?1 AND found = ?2 AND rowid IN (
                       SELECT row FROM search_rows
                       WHERE found = ?2 AND id >= ?3 AND id < ?4)
                     ORDER BY length(highlight(search, 3, char(1), '')) - length(text) DESC,
                       length(id), id LIMIT 1";
    let upper = format!("{id}$");
    lookup(db, sql, params![any, found.key(), id, upper])
}

fn sections_with(
    connection: &Connection,
    word: &str,
    found: Found,
) -> Result<HashMap<String, Ranked>, Error> {
    let sql = "SELECT block, MIN(rank), page, held_by FROM (SELECT CASE WHEN instr(id, '#') > 0
               THEN substr(id, 1, instr(id, '#') - 1) ELSE id END AS block, rank, page, held_by
               FROM search WHERE search MATCH ?1 AND found = ?2) GROUP BY block";
    collect(connection, sql, params![prefix(word), found.key()], |r| {
        let ranked = Ranked {
            rank: r.get(1)?,
            page: r.get(2)?,
            table: r.get(3)?,
        };
        Ok((r.get(0)?, ranked))
    })
}

fn prefix(word: &str) -> String {
    format!("\"{}\"*", word.replace('"', ""))
}

pub(super) fn write_index(db: &Connection, writes: &[IndexWrite]) -> Result<(), Error> {
    let select = "SELECT row FROM search_rows WHERE found = ?1 AND id = ?2";
    let add = "INSERT INTO search (found, id, page, text, held_by) VALUES (?1, ?2, ?3, ?4, ?5)";
    let link = "INSERT INTO search_rows (found, id, row) VALUES (?1, ?2, last_insert_rowid())";
    for write in writes {
        let key = [write.found.key(), write.id.as_str()];
        if let Some(row) = lookup::<i64>(db, select, key)? {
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
