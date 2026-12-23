use liquid_core::{Error, Found, Hit, IndexWrite, PageId};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashMap;

use crate::{collect, execute, failed, lookup};

pub(super) fn search(
    db: &Connection,
    words: &[String],
    found: Found,
    limit: usize,
) -> Result<Vec<Hit>, Error> {
    let Some((first, rest)) = words.split_first() else {
        return Ok(Vec::new());
    };
    let mut matched = sections_with(db, first, found)?;
    for word in rest {
        if matched.is_empty() {
            return Ok(Vec::new());
        }
        let here = sections_with(db, word, found)?;
        matched.retain(|block, rank| {
            let Some(more) = here.get(block) else {
                return false;
            };
            *rank += more;
            true
        });
    }
    let mut ranked: Vec<(String, f64)> = matched.into_iter().collect();
    ranked.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let any = words
        .iter()
        .map(|word| prefix(word))
        .collect::<Vec<_>>()
        .join(" OR ");
    let sql = "SELECT page, CASE WHEN found IN ('text', 'row', 'comment')
                     THEN snippet(search, 3, '', '', '…', 12) ELSE text END FROM search
                     WHERE search MATCH ?1 AND found = ?2 AND rowid IN (
                       SELECT row FROM search_rows
                       WHERE found = ?2 AND id >= ?3 AND id < ?4) ORDER BY rank LIMIT 1";
    let mut query = db.prepare_cached(sql).map_err(failed)?;
    let mut hits = Vec::new();
    for (id, _) in ranked.into_iter().take(limit) {
        let upper = format!("{id}$");
        let shown = query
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
                shown_id: None,
            });
        }
    }
    Ok(hits)
}

fn sections_with(
    connection: &Connection,
    word: &str,
    found: Found,
) -> Result<HashMap<String, f64>, Error> {
    let sql = "SELECT block, MIN(rank) FROM (SELECT CASE WHEN instr(id, '#') > 0
               THEN substr(id, 1, instr(id, '#') - 1) ELSE id END AS block, rank
               FROM search WHERE search MATCH ?1 AND found = ?2) GROUP BY block";
    collect(connection, sql, params![prefix(word), found.key()], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })
}

fn prefix(word: &str) -> String {
    format!("\"{}\"*", word.replace('"', ""))
}

pub(super) fn write_index(db: &Connection, writes: &[IndexWrite]) -> Result<(), Error> {
    let select = "SELECT row FROM search_rows WHERE found = ?1 AND id = ?2";
    let add = "INSERT INTO search (found, id, page, text) VALUES (?1, ?2, ?3, ?4)";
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
            execute(db, add, params![key[0], key[1], page, entry.text])?;
            execute(db, link, key)?;
        }
    }
    Ok(())
}
