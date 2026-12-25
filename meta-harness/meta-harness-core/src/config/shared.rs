use rusqlite::{Connection, params};
use sha2::Digest as _;

use super::{Blocks, Change, apply, diff_blocks, json};
use crate::database::failed;
use crate::store::parse;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS stored_block (
    number INTEGER PRIMARY KEY, hash BLOB NOT NULL UNIQUE, block TEXT NOT NULL);
";

pub(crate) fn save(db: &Connection, blocks: &Blocks) -> Result<String, String> {
    let mut insert = db
        .prepare_cached("INSERT OR IGNORE INTO stored_block (hash, block) VALUES (?1, ?2)")
        .map_err(failed)?;
    let mut find = db
        .prepare_cached("SELECT number FROM stored_block WHERE hash = ?1")
        .map_err(failed)?;
    let mut numbers: Vec<i64> = Vec::new();
    for difference in diff_blocks(blocks, &Blocks::default()) {
        let block = json(&difference.change);
        let hash = sha2::Sha256::digest(&block);
        insert
            .execute(params![hash.as_slice(), block])
            .map_err(failed)?;
        let number = find.query_row([hash.as_slice()], |row| row.get(0));
        numbers.push(number.map_err(failed)?);
    }
    Ok(json(&numbers))
}

pub(crate) fn load(db: &Connection, stored: &str) -> Result<Blocks, String> {
    if !stored.starts_with('[') {
        return parse(stored);
    }
    let mut find = db
        .prepare_cached("SELECT block FROM stored_block WHERE number = ?1")
        .map_err(failed)?;
    let mut blocks = Blocks::default();
    for number in parse::<Vec<i64>>(stored)? {
        let block: String = find.query_row([number], |row| row.get(0)).map_err(failed)?;
        apply(&mut blocks, parse::<Change>(&block)?);
    }
    Ok(blocks)
}
