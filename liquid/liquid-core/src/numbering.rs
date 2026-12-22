use std::collections::HashSet;
use std::fmt;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ROOT, ReadDoc, ScalarValue, Value};
use serde::{Deserialize, Serialize};

use crate::database::{self, Index};
use crate::model::{self, TABLES};
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_table::table_changed;
use crate::{
    BlockId, Cell, Created, Document, Error, FieldId, FieldKind, Found, Hit, Place, RowId,
};

pub const MAX_PREFIX: usize = 10;
const MAX_NUMBER: u64 = 1 << 53;
const REGISTERED: &str = "prefix:";
pub(crate) const PREFIX: &str = "prefix";
pub(crate) const NUMBER: &str = "row-number";
pub(crate) const GIVEN: &str = "last-row-number";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumberedId {
    pub prefix: String,
    pub number: Option<u64>,
    pub shared: bool,
}

impl fmt::Display for NumberedId {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.number {
            Some(number) => write!(to, "{}-{number}", self.prefix),
            None => write!(to, "{}-…", self.prefix),
        }
    }
}

fn allowed(prefix: &str) -> bool {
    prefix.len() <= MAX_PREFIX
        && prefix.starts_with(|first: char| first.is_ascii_uppercase())
        && prefix
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
}

fn checked(prefix: &str) -> Result<String, Error> {
    let prefix = prefix.trim().to_ascii_uppercase();
    if !allowed(&prefix) {
        return Err(Error::Refused(format!(
            "A prefix has 1 to {MAX_PREFIX} letters and digits and starts with a letter."
        )));
    }
    Ok(prefix)
}

fn whole(digits: &str) -> Option<u64> {
    let plain = !digits.is_empty()
        && !digits.starts_with('0')
        && digits.bytes().all(|byte| byte.is_ascii_digit());
    let number = plain.then(|| digits.parse().ok()).flatten()?;
    (number < MAX_NUMBER).then_some(number)
}

fn read_id(text: &str) -> Vec<(String, u64)> {
    let text = text.trim().to_ascii_uppercase();
    let pair = |prefix: &str, digits: &str| {
        Some((prefix.to_owned(), whole(digits)?)).filter(|(prefix, _)| allowed(prefix))
    };
    if let Some((prefix, digits)) = text.split_once(['-', ' ']) {
        return pair(prefix, digits).into_iter().collect();
    }
    (1..text.len())
        .filter(|at| text.is_char_boundary(*at))
        .filter_map(|at| pair(&text[..at], &text[at..]))
        .collect()
}

pub(crate) fn number_in(prefix: &str, text: &str) -> Option<u64> {
    whole(text.trim()).or_else(|| {
        let mut read = read_id(text).into_iter();
        Some(read.find(|(known, _)| known == prefix)?.1)
    })
}

pub(crate) fn given(doc: &AutoCommit, table: &ObjId) -> Option<u64> {
    let known = doc.get_all(table, GIVEN).ok()?.into_iter();
    known
        .filter_map(|(value, _)| match value {
            Value::Scalar(value) => value.as_u64(),
            Value::Object(_) => None,
        })
        .max()
}

fn put_number(doc: &mut AutoCommit, obj: &ObjId, key: &str, number: u64) -> Result<(), Error> {
    Ok(doc.put(obj, key, ScalarValue::Uint(number))?)
}

pub(crate) fn number_row(
    doc: &mut AutoCommit,
    table: &ObjId,
    row: &ObjId,
) -> Result<Option<u64>, Error> {
    let Some(last) = given(doc, table) else {
        return Ok(None);
    };
    put_number(doc, row, NUMBER, last + 1)?;
    put_number(doc, table, GIVEN, last + 1)?;
    Ok(Some(last + 1))
}

pub(crate) fn number_rows(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    column: Option<&FieldId>,
) -> Result<bool, Error> {
    let table = database::entry(doc, block)?;
    let rows = database::map(doc, &table, database::ROWS)?;
    let mut taken: HashSet<u64> = index.rows.iter().filter_map(|row| row.number).collect();
    let mut brought = vec![None; index.rows.len()];
    if let Some(field) = column {
        for (row, number) in index.rows.iter().zip(&mut brought) {
            *number = match row.cells.get(field.as_str()) {
                _ if row.number.is_some() => None,
                Some(Cell::Text(text)) => {
                    whole(text.trim()).or_else(|| read_id(text).first().map(|(_, number)| *number))
                }
                Some(Cell::Number(number)) => whole(&number.to_string()),
                _ => None,
            }
            .filter(|number| taken.insert(*number));
        }
    }
    let before = given(doc, &table);
    let highest = taken.iter().max().copied().unwrap_or_default();
    let mut last = before.unwrap_or_default().max(highest);
    let mut wrote = false;
    for (row, brought) in index.rows.iter_mut().zip(brought) {
        if row.number.is_some() {
            continue;
        }
        let number = brought.unwrap_or_else(|| {
            last += 1;
            last
        });
        let entry = model::child(doc, &rows, row.id.as_str()).ok_or(Error::NotFound)?;
        put_number(doc, &entry, NUMBER, number)?;
        row.number = Some(number);
        wrote = true;
    }
    if before != Some(last) {
        put_number(doc, &table, GIVEN, last)?;
        wrote = true;
    }
    index.show_ids(doc, block)?;
    Ok(wrote)
}

pub(crate) fn prefixes(doc: &AutoCommit, block: &BlockId) -> Result<Vec<(FieldId, String)>, Error> {
    let fields = database::map(doc, &database::entry(doc, block)?, database::FIELDS)?;
    Ok(model::sorted_in(doc, &fields)
        .into_iter()
        .filter(|field| database::kind(field.get(model::KIND)) == Some(FieldKind::Id))
        .map(|field| {
            let prefix = field.get(PREFIX).unwrap_or_default().to_owned();
            (FieldId::stored(&field.id), prefix)
        })
        .collect())
}

fn put_prefix(
    doc: &mut AutoCommit,
    block: &BlockId,
    field: &FieldId,
    prefix: &str,
) -> Result<(), Error> {
    let (entry, kind) = database::field(doc, block, field)?;
    if kind != FieldKind::Id {
        return Err(Error::WrongKind);
    }
    Ok(doc.put(&entry, PREFIX, prefix)?)
}

fn owners(doc: &AutoCommit, prefix: &str) -> Vec<BlockId> {
    let Some(tables) = model::child(doc, &ROOT, TABLES) else {
        return Vec::new();
    };
    let key = format!("{REGISTERED}{prefix}");
    doc.map_range(&tables, ..)
        .filter(|table| matches!(doc.get(table.id(), key.as_str()), Ok(Some(_))))
        .map(|table| BlockId::stored(&table.key))
        .collect()
}

fn free(doc: &AutoCommit, wanted: &str, table: &BlockId) -> String {
    let base = wanted.trim_end_matches(|last: char| last.is_ascii_digit());
    std::iter::once(wanted.to_owned())
        .chain((2_u32..).map(|number| {
            let digits = number.to_string();
            let kept = base.len().min(MAX_PREFIX - digits.len());
            format!("{}{digits}", &base[..kept])
        }))
        .find(|prefix| owners(doc, prefix).iter().all(|owner| owner == table))
        .expect("prefixes do not run out")
}

fn register(
    doc: &mut AutoCommit,
    table: &BlockId,
    prefix: &str,
    owned: bool,
) -> Result<bool, Error> {
    let tables = model::child(doc, &ROOT, TABLES).ok_or(Error::NotFound)?;
    let entry = model::child(doc, &tables, table.as_str()).ok_or(Error::NotFound)?;
    let key = format!("{REGISTERED}{prefix}");
    if doc.get(&entry, key.as_str())?.is_some() == owned {
        return Ok(false);
    }
    if owned {
        doc.put(&entry, key, true)?;
    } else {
        doc.delete(&entry, key.as_str())?;
    }
    Ok(true)
}

pub(crate) fn release(doc: &mut AutoCommit, entry: &ObjId) -> Result<(), Error> {
    let held: Vec<String> = doc
        .map_range(entry, ..)
        .map(|item| item.key.to_string())
        .filter(|key| key.starts_with(REGISTERED))
        .collect();
    for key in held {
        doc.delete(entry, key.as_str())?;
    }
    Ok(())
}

fn claim(
    workspace: &mut AutoCommit,
    table: &BlockId,
    wanted: Vec<(FieldId, String)>,
) -> Result<(bool, Vec<(FieldId, String)>), Error> {
    let mut listed = false;
    let mut renamed = Vec::new();
    for (field, prefix) in wanted {
        let own = free(workspace, &prefix, table);
        listed |= own != prefix && register(workspace, table, &prefix, false)?;
        listed |= register(workspace, table, &own, true)?;
        if own != prefix {
            renamed.push((field, own));
        }
    }
    Ok((listed, renamed))
}

pub(crate) fn claim_copied(
    workspace: &mut AutoCommit,
    table: &BlockId,
    doc: &mut AutoCommit,
) -> Result<(), Error> {
    for (field, prefix) in claim(workspace, table, prefixes(doc, table)?)?.1 {
        put_prefix(doc, table, &field, &prefix)?;
    }
    Ok(())
}

impl<S: Store> Workspace<S> {
    fn own_prefix(&mut self, table: &BlockId, prefix: &str) -> Result<String, Error> {
        let prefix = checked(prefix)?;
        let workspace = self.doc(&Document::Workspace)?;
        if owners(workspace, &prefix)
            .iter()
            .any(|owner| owner != table)
        {
            return Err(Error::Refused(format!(
                "“{prefix}” is already used in this Workspace."
            )));
        }
        register(workspace, table, &prefix, true)?;
        Ok(prefix)
    }

    pub(crate) fn write_add_id_field(
        &mut self,
        block: &BlockId,
        place: Place<&FieldId>,
        name: &str,
        prefix: &str,
        numbers: Option<&FieldId>,
    ) -> Result<Written, Error> {
        if !prefixes(self.table_doc(block)?, block)?.is_empty() {
            return Err(Error::Refused("This Table already has an ID field.".into()));
        }
        let prefix = self.own_prefix(block, prefix)?;
        let (doc, index) = self.table_index(block)?;
        if let Some(column) = numbers
            && !matches!(
                database::field_kind(doc, block, column)?,
                FieldKind::Text | FieldKind::Number
            )
        {
            return Err(Error::WrongKind);
        }
        let field = database::add_field(doc, block, place, name, FieldKind::Id)?;
        put_prefix(doc, block, &field, &prefix)?;
        number_rows(doc, index, block, numbers)?;
        Ok(table_changed(block, Some(Created::Field(field))).also(vec![Document::Workspace]))
    }

    pub(crate) fn write_set_prefix(
        &mut self,
        block: &BlockId,
        field: &FieldId,
        prefix: &str,
    ) -> Result<Written, Error> {
        let prefix = self.own_prefix(block, prefix)?;
        let (doc, index) = self.table_index(block)?;
        put_prefix(doc, block, field, &prefix)?;
        index.show_ids(doc, block)?;
        Ok(table_changed(block, None).also(vec![Document::Workspace]))
    }

    pub(crate) fn settle_ids(&mut self, documents: &[Document]) -> Result<Vec<Document>, Error> {
        let mut touched = Vec::new();
        for document in documents {
            let Document::Table(table) = document else {
                continue;
            };
            let (doc, index) = match self.database_index(table) {
                Ok(found) => found,
                Err(Error::NotFound) => continue,
                Err(error) => return Err(error),
            };
            if given(doc, &database::entry(doc, table)?).is_none() {
                continue;
            }
            number_rows(doc, index, table, None)?;
            let wanted = prefixes(doc, table)?;
            let workspace = self.doc(&Document::Workspace)?;
            let listed = model::child(workspace, &ROOT, TABLES)
                .and_then(|tables| model::child(workspace, &tables, table.as_str()));
            if listed.is_none() {
                continue;
            }
            let (listed, renamed) = claim(workspace, table, wanted)?;
            touched.extend(listed.then_some(Document::Workspace));
            let (doc, index) = self.database_index(table)?;
            for (field, prefix) in renamed {
                put_prefix(doc, table, &field, &prefix)?;
            }
            index.show_ids(doc, table)?;
        }
        Ok(touched)
    }

    pub fn rows_with_id(&mut self, id: &str) -> Result<Vec<(BlockId, RowId)>, Error> {
        let mut found = Vec::new();
        for (prefix, number) in read_id(id) {
            for table in owners(self.doc(&Document::Workspace)?, &prefix) {
                let index = match self.table_index(&table) {
                    Ok((_, index)) => index,
                    Err(Error::NotFound) => continue,
                    Err(error) => return Err(error),
                };
                let rows = index.rows.iter().filter(|row| row.number == Some(number));
                found.extend(rows.map(|row| (table.clone(), row.id.clone())));
            }
        }
        Ok(found)
    }

    pub fn id_hits(&mut self, id: &str) -> Result<Vec<Hit>, Error> {
        let mut hits = Vec::new();
        for (table, row) in self.rows_with_id(id)? {
            let writes = self.row_writes(&table, Some(std::slice::from_ref(&row)))?;
            let field = prefixes(self.table_doc(&table)?, &table)?
                .into_iter()
                .next();
            let cells = self.table_index(&table)?.1.cells(&row);
            let shown = match field.and_then(|(field, _)| cells?.get(field.as_str())) {
                Some(Cell::Id(id)) => Some(id.to_string()),
                _ => None,
            };
            hits.extend(writes.into_iter().map(|write| Hit {
                found: Found::Row,
                id: write.id,
                page: None,
                text: write.entry.map(|entry| entry.text).unwrap_or_default(),
                shown_id: shown.clone(),
            }));
        }
        Ok(hits)
    }
}
