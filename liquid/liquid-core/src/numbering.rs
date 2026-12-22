use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ChangeHash, ObjId, ROOT, ReadDoc, ScalarValue, Value};

use crate::database::{self, Index};
use crate::model::{self, TABLES};
use crate::shown_id::{self, MAX_NUMBER, MAX_PREFIX, allowed};
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_table::table_changed;
use crate::{
    BlockId, Cell, Created, Document, Error, FieldId, FieldKind, Found, Hit, Place, RowId,
};

const REGISTERED: &str = "prefix:";
pub(crate) const PREFIX: &str = "prefix";
pub(crate) const NUMBER: &str = "row-number";
pub(crate) const GIVEN: &str = "last-row-number";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdOffer {
    pub prefix: String,
    pub numbered: bool,
    pub column: Option<FieldId>,
    pub from_column: usize,
    pub new_numbers: usize,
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

fn next(last: u64) -> Result<u64, Error> {
    if last >= MAX_NUMBER {
        return Err(Error::Refused(
            "This Table has no number left for another row.".into(),
        ));
    }
    Ok(last + 1)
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

pub(crate) fn gave_the_numbers(
    doc: &AutoCommit,
    block: &BlockId,
    base: &[ChangeHash],
    newest: ChangeHash,
    undoing: bool,
) -> bool {
    let Ok(table) = database::entry(doc, block) else {
        return false;
    };
    let count = |found: Result<Vec<(Value<'_>, ObjId)>, _>| -> Vec<u64> {
        let found = found.unwrap_or_default().into_iter();
        found.filter_map(|(value, _)| value.as_u64()).collect()
    };
    let gave = count(doc.get_all_at(&table, GIVEN, std::slice::from_ref(&newest)));
    let now = count(doc.get_all(&table, GIVEN));
    count(doc.get_all_at(&table, GIVEN, base)).is_empty()
        && !gave.is_empty()
        && now == if undoing { gave } else { Vec::new() }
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
    let number = next(last)?;
    put_number(doc, row, NUMBER, number)?;
    put_number(doc, table, GIVEN, number)?;
    Ok(Some(number))
}

fn numbers_of(index: &Index, column: &FieldId, prefix: &str) -> Vec<Option<u64>> {
    let mut taken = HashSet::new();
    let keys = index
        .rows
        .iter()
        .map(|row| match row.cells.get(column.as_str()) {
            Some(Cell::Text(key)) => shown_id::number(key.trim())
                .or_else(|| shown_id::number_in(&[prefix], key))
                .or_else(|| Some(shown_id::readings(key).first()?.1)),
            Some(Cell::Number(key)) => shown_id::number(&key.to_string()),
            _ => None,
        });
    keys.map(|number| number.filter(|number| taken.insert(*number)))
        .collect()
}

fn commonest_prefix(index: &Index, column: &FieldId) -> Option<String> {
    let mut filled = 0;
    let mut prefixes: HashMap<String, usize> = HashMap::new();
    for row in &index.rows {
        if let Some(Cell::Text(key)) = row.cells.get(column.as_str()) {
            filled += 1;
            for (prefix, _) in shown_id::readings(key) {
                *prefixes.entry(prefix).or_default() += 1;
            }
        }
    }
    let (prefix, count) = prefixes
        .into_iter()
        .max_by_key(|(prefix, count)| (*count, Reverse(prefix.len()), Reverse(prefix.clone())))?;
    (count * 2 > filled).then_some(prefix)
}

fn prefix_from(name: &str) -> String {
    let letters = name.chars().filter(char::is_ascii_alphanumeric);
    letters
        .skip_while(char::is_ascii_digit)
        .take(3)
        .collect::<String>()
        .to_ascii_uppercase()
}

pub(crate) fn number_rows(
    doc: &mut AutoCommit,
    index: &mut Index,
    block: &BlockId,
    keys: Option<(&FieldId, &str)>,
) -> Result<bool, Error> {
    let table = database::entry(doc, block)?;
    let rows = database::map(doc, &table, database::ROWS)?;
    let brought = keys.map_or_else(
        || vec![None; index.rows.len()],
        |(column, prefix)| numbers_of(index, column, prefix),
    );
    let known = index.rows.iter().filter_map(|row| row.number);
    let highest = known.chain(brought.iter().flatten().copied()).max();
    let before = given(doc, &table);
    let mut last = before.max(highest).unwrap_or_default();
    let mut wrote = false;
    for (row, brought) in index.rows.iter_mut().zip(brought) {
        if row.number.is_some() {
            continue;
        }
        let number = match brought {
            Some(number) => number,
            None => {
                last = next(last)?;
                last
            }
        };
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

fn held(doc: &AutoCommit, entry: &ObjId) -> Vec<String> {
    doc.map_range(entry, ..)
        .filter_map(|item| Some(item.key.strip_prefix(REGISTERED)?.to_owned()))
        .collect()
}

fn registered(doc: &AutoCommit, table: &BlockId) -> Vec<String> {
    model::child(doc, &ROOT, TABLES)
        .and_then(|tables| model::child(doc, &tables, table.as_str()))
        .map_or_else(Vec::new, |entry| held(doc, &entry))
}

pub(crate) fn release(doc: &mut AutoCommit, entry: &ObjId) -> Result<(), Error> {
    for prefix in held(doc, entry) {
        doc.delete(entry, format!("{REGISTERED}{prefix}"))?;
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
        if numbers.is_some() && given(doc, &database::entry(doc, block)?).is_some() {
            return Err(Error::Refused(
                "The rows of this Table keep the numbers they have.".into(),
            ));
        }
        let field = database::add_field(doc, block, place, name, FieldKind::Id)?;
        put_prefix(doc, block, &field, &prefix)?;
        number_rows(
            doc,
            index,
            block,
            numbers.map(|column| (column, prefix.as_str())),
        )?;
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

    pub(crate) fn settle_ids(
        &mut self,
        documents: &[Document],
        before: &HashSet<(BlockId, FieldId, String)>,
    ) -> Result<Vec<Document>, Error> {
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
            let mut wanted = prefixes(doc, table)?;
            wanted.retain(|(field, prefix)| {
                !before.contains(&(table.clone(), field.clone(), prefix.clone()))
            });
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

    pub(crate) fn own_prefixes(&mut self, table: &BlockId) -> Result<Vec<String>, Error> {
        let mut own: Vec<String> = prefixes(self.table_doc(table)?, table)?
            .into_iter()
            .map(|(_, prefix)| prefix)
            .collect();
        for prefix in registered(self.doc(&Document::Workspace)?, table) {
            if !own.contains(&prefix) {
                own.push(prefix);
            }
        }
        Ok(own)
    }

    pub fn id_offer(&mut self, table: &BlockId, prefix: Option<&str>) -> Result<IdOffer, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let (doc, index) = self.table_index(table)?;
        let counted = given(doc, &database::entry(doc, table)?).is_some();
        let column = database
            .fields
            .iter()
            .filter(|field| !counted && field.kind == FieldKind::Text)
            .find_map(|field| Some((field.id.clone(), commonest_prefix(index, &field.id)?)));
        let waiting = index.rows.iter().filter(|row| row.number.is_none()).count();
        let numbered = waiting < index.rows.len();
        let wanted = match (&column, prefix) {
            (_, Some(prefix)) => prefix.trim().to_ascii_uppercase(),
            (Some((_, prefix)), None) => prefix.clone(),
            (None, None) => prefix_from(&database.name),
        };
        let prefix = match prefix {
            None if allowed(&wanted) => free(self.doc(&Document::Workspace)?, &wanted, table),
            _ => wanted,
        };
        let index = self.table_index(table)?.1;
        let from_column = column.as_ref().map_or(0, |(column, _)| {
            let numbers = numbers_of(index, column, &prefix);
            numbers.into_iter().flatten().count()
        });
        Ok(IdOffer {
            prefix,
            numbered,
            column: column.map(|(column, _)| column),
            from_column,
            new_numbers: waiting - from_column,
        })
    }

    pub fn rows_with_id(&mut self, id: &str) -> Result<Vec<(BlockId, RowId)>, Error> {
        let mut tables = Vec::new();
        for (prefix, _) in shown_id::readings(id) {
            for table in owners(self.doc(&Document::Workspace)?, &prefix) {
                if !tables.contains(&table) {
                    tables.push(table);
                }
            }
        }
        let mut found = Vec::new();
        for table in tables {
            match self.rows_named(&table, id) {
                Ok(rows) => found.extend(rows.into_iter().map(|row| (table.clone(), row))),
                Err(Error::NotFound) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(found)
    }

    pub(crate) fn rows_named(&mut self, table: &BlockId, id: &str) -> Result<Vec<RowId>, Error> {
        let Some(number) = shown_id::number_in(&self.own_prefixes(table)?, id) else {
            return Ok(Vec::new());
        };
        let rows = self.table_index(table)?.1.rows.iter();
        Ok(rows
            .filter(|row| row.number == Some(number))
            .map(|row| row.id.clone())
            .collect())
    }

    pub fn id_at_end(&mut self, text: &str) -> Result<Option<(String, Vec<Hit>)>, Error> {
        let Some(id) = shown_id::at_end(text) else {
            return Ok(None);
        };
        Ok(Some((id.to_owned(), self.id_hits(id)?)))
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
