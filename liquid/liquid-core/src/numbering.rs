use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ROOT, ReadDoc, ScalarValue};

use crate::database::{self, Index};
use crate::model::{self, TABLES, TEMPLATE};
use crate::shown_id::{self, MAX_NUMBER, MAX_PREFIX, allowed};
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::workspace_table::table_changed;
use crate::{
    BlockId, Cell, Created, Document, Error, FieldId, FieldKind, Found, Hit, Place, RowId,
};

const REGISTERED: &str = "prefix:";
const CARRIED: &str = "carried:";
pub(crate) const PREFIX: &str = "prefix";
pub(crate) const NUMBER: &str = "row-number";
pub(crate) const GIVEN: &str = "last-row-number";
const BEGUN: &str = "row-numbers-begun";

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

fn counts(doc: &AutoCommit, table: &ObjId, key: &str) -> Vec<u64> {
    let known = doc.get_all(table, key).unwrap_or_default().into_iter();
    known.filter_map(|(value, _)| value.as_u64()).collect()
}

fn round_of(key: &str, name: &str) -> Option<u32> {
    match key.strip_prefix(name)? {
        "" => Some(1),
        round => round.strip_prefix(':')?.parse().ok(),
    }
}

fn in_round(name: &str, round: u32) -> String {
    match round {
        1 => name.to_owned(),
        _ => format!("{name}:{round}"),
    }
}

fn round(doc: &AutoCommit, table: &ObjId) -> u32 {
    let keys = doc.map_range(table, ..);
    keys.filter_map(|item| round_of(&item.key, GIVEN))
        .max()
        .unwrap_or(1)
}

pub(crate) fn is_number(key: &str) -> bool {
    [NUMBER, GIVEN, BEGUN]
        .iter()
        .any(|name| round_of(key, name).is_some())
}

pub(crate) fn number_key(doc: &AutoCommit, table: &ObjId) -> String {
    in_round(NUMBER, round(doc, table))
}

pub(crate) fn given(doc: &AutoCommit, table: &ObjId) -> Option<u64> {
    let key = in_round(GIVEN, round(doc, table));
    counts(doc, table, &key).into_iter().max()
}

pub(crate) fn copied(
    doc: &AutoCommit,
    obj: &ObjId,
    key: &str,
    value: ScalarValue,
) -> Option<ScalarValue> {
    if round_of(key, BEGUN).is_some() {
        return None;
    }
    let highest = round_of(key, GIVEN).and_then(|_| counts(doc, obj, key).into_iter().max());
    Some(highest.map_or(value, ScalarValue::Uint))
}

fn starts_over(doc: &AutoCommit, table: &ObjId) -> Result<bool, Error> {
    let fields = database::map(doc, table, database::FIELDS)?;
    let added = doc.map_range(&fields, ..).any(|field| {
        let kind = model::string(doc, &field.id(), model::KIND);
        kind.as_deref().and_then(FieldKind::of) == Some(FieldKind::Id)
            && !model::is_undone(doc, &field.id())
    });
    let begun = counts(doc, table, &in_round(BEGUN, round(doc, table)));
    let given = given(doc, table);
    Ok(!added && !begun.is_empty() && begun.iter().all(|begun| Some(*begun) == given))
}

fn put_number(doc: &mut AutoCommit, obj: &ObjId, key: &str, number: u64) -> Result<(), Error> {
    Ok(doc.put(obj, key, ScalarValue::Uint(number))?)
}

pub(crate) fn number_of(
    doc: &AutoCommit,
    table: &ObjId,
    row: &ObjId,
) -> Result<Option<u64>, Error> {
    let held = doc.get(row, number_key(doc, table))?;
    Ok(held.and_then(|(value, _)| value.as_u64()))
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
    let round = round(doc, table);
    put_number(doc, row, &in_round(NUMBER, round), number)?;
    put_number(doc, table, &in_round(GIVEN, round), number)?;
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
    let round = round(doc, &table);
    let number_key = in_round(NUMBER, round);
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
        if !row.awaits_number() {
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
        put_number(doc, &entry, &number_key, number)?;
        row.number = Some(number);
        wrote = true;
    }
    if before != Some(last) {
        put_number(doc, &table, &in_round(GIVEN, round), last)?;
        wrote = true;
    }
    index.show_ids(doc, block)?;
    Ok(wrote)
}

pub(crate) fn prefixes(doc: &AutoCommit, block: &BlockId) -> Result<Vec<(FieldId, String)>, Error> {
    let fields = database::map(doc, &database::entry(doc, block)?, database::FIELDS)?;
    Ok(model::sorted_in(doc, &fields)
        .into_iter()
        .filter(|field| field.get(model::KIND).and_then(FieldKind::of) == Some(FieldKind::Id))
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
    marked(doc, &format!("{REGISTERED}{prefix}"))
}

fn carriers(doc: &AutoCommit, prefix: &str) -> Vec<BlockId> {
    marked(doc, &format!("{CARRIED}{prefix}"))
}

pub(crate) fn is_carried(key: &str) -> bool {
    key.starts_with(CARRIED)
}

fn is_free(doc: &AutoCommit, prefix: &str, table: &BlockId) -> bool {
    let owners = owners(doc, prefix);
    match owners.is_empty() {
        true => carriers(doc, prefix).is_empty(),
        false => owners.iter().all(|owner| owner == table),
    }
}

pub(crate) fn carry(doc: &mut AutoCommit, table: &BlockId, prefix: &str) -> Result<(), Error> {
    let tables = model::child(doc, &ROOT, TABLES).ok_or(Error::NotFound)?;
    let entry = model::child(doc, &tables, table.as_str()).ok_or(Error::NotFound)?;
    let key = format!("{CARRIED}{prefix}");
    if doc.get(&entry, key.as_str())?.is_none() {
        doc.put(&entry, key, true)?;
    }
    Ok(())
}

fn listed(doc: &AutoCommit, table: &BlockId, mark: &str) -> Vec<String> {
    model::child(doc, &ROOT, TABLES)
        .and_then(|tables| model::child(doc, &tables, table.as_str()))
        .map_or_else(Vec::new, |entry| keyed(doc, &entry, mark))
}

fn marked(doc: &AutoCommit, key: &str) -> Vec<BlockId> {
    let Some(tables) = model::child(doc, &ROOT, TABLES) else {
        return Vec::new();
    };
    doc.map_range(&tables, ..)
        .filter(|table| matches!(doc.get(table.id(), key), Ok(Some(_))))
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
        .find(|prefix| is_free(doc, prefix, table))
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

fn keyed(doc: &AutoCommit, entry: &ObjId, mark: &str) -> Vec<String> {
    doc.map_range(entry, ..)
        .filter_map(|item| Some(item.key.strip_prefix(mark)?.to_owned()))
        .collect()
}

fn held(doc: &AutoCommit, entry: &ObjId) -> Vec<String> {
    keyed(doc, entry, REGISTERED)
}

fn registered(doc: &AutoCommit, table: &BlockId) -> Vec<String> {
    listed(doc, table, REGISTERED)
}

pub(crate) fn release(doc: &mut AutoCommit, entry: &ObjId) -> Result<(), Error> {
    for mark in [REGISTERED, CARRIED] {
        for prefix in keyed(doc, entry, mark) {
            doc.delete(entry, format!("{mark}{prefix}"))?;
        }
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
        if self.table_template(table)?.is_some() {
            return Ok(prefix);
        }
        let workspace = self.doc(&Document::Workspace)?;
        if !is_free(workspace, &prefix, table) {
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
        let table = database::entry(doc, block)?;
        let over = starts_over(doc, &table)?;
        let begins = over || given(doc, &table).is_none();
        if numbers.is_some() && !begins {
            return Err(Error::Refused(
                "The rows of this Table keep the numbers they have.".into(),
            ));
        }
        if over {
            let next = round(doc, &table) + 1;
            put_number(doc, &table, &in_round(GIVEN, next), 0)?;
            index.forget_numbers();
        }
        let field = database::add_field(doc, block, place, name, FieldKind::Id)?;
        put_prefix(doc, block, &field, &prefix)?;
        number_rows(
            doc,
            index,
            block,
            numbers.map(|column| (column, prefix.as_str())),
        )?;
        if begins && let Some(given) = given(doc, &table) {
            let begun = in_round(BEGUN, round(doc, &table));
            put_number(doc, &table, &begun, given)?;
        }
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
        before: Option<&HashSet<(BlockId, FieldId, String)>>,
    ) -> Result<Vec<Document>, Error> {
        let mut touched = Vec::new();
        for document in documents {
            let Document::Table(table) = document else {
                continue;
            };
            let mut wanted = match prefixes(self.doc(document)?, table) {
                Ok(found) => found,
                Err(Error::NotFound) => continue,
                Err(error) => return Err(error),
            };
            if wanted.is_empty() {
                continue;
            }
            let (doc, index) = self.database_index(table)?;
            if index.awaits_numbers() || given(doc, &database::entry(doc, table)?).is_none() {
                number_rows(doc, index, table, None)?;
            }
            let workspace = self.doc(&Document::Workspace)?;
            let listed = model::child(workspace, &ROOT, TABLES)
                .and_then(|tables| model::child(workspace, &tables, table.as_str()))
                .filter(|entry| model::string(workspace, entry, TEMPLATE).is_none());
            let Some(listed) = listed else {
                continue;
            };
            let held = held(workspace, &listed);
            wanted.retain(|(field, prefix)| {
                let named = (table.clone(), field.clone(), prefix.clone());
                !held.contains(prefix) || before.is_some_and(|before| !before.contains(&named))
            });
            if wanted.is_empty() {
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

    pub(crate) fn carried_prefixes(&mut self, table: &BlockId) -> Result<Vec<String>, Error> {
        Ok(listed(self.doc(&Document::Workspace)?, table, CARRIED))
    }

    pub(crate) fn numbers_itself(
        &mut self,
        table: &BlockId,
        row: Option<&RowId>,
        id: &shown_id::NumberedId,
    ) -> Result<bool, Error> {
        let own = self.own_prefixes(table)?.contains(&id.prefix);
        let doc = self.table_doc(table)?;
        let entry = row.and_then(|row| database::any_row(doc, table, row));
        let number = entry
            .map(|entry| number_of(doc, &database::entry(doc, table)?, &entry))
            .transpose()?
            .flatten();
        Ok(own && number.is_some() && number == id.number)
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
        let entry = database::entry(doc, table)?;
        let begins = given(doc, &entry).is_none() || starts_over(doc, &entry)?;
        let column = database
            .fields
            .iter()
            .filter(|field| begins && field.kind == FieldKind::Text)
            .find_map(|field| Some((field.id.clone(), commonest_prefix(index, &field.id)?)));
        let unnumbered = index.rows.iter().filter(|row| row.awaits_number()).count();
        let waiting = if begins { index.rows.len() } else { unnumbered };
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
            let workspace = self.doc(&Document::Workspace)?;
            let mut holders = owners(workspace, &prefix);
            holders.extend(carriers(workspace, &prefix));
            for table in holders {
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
        let numbers = shown_id::numbers_in(&self.own_prefixes(table)?, id);
        let carried = self.carried_prefixes(table)?;
        let mut brought = shown_id::readings(id);
        brought.retain(|(prefix, _)| carried.contains(prefix));
        if numbers.is_empty() && brought.is_empty() {
            return Ok(Vec::new());
        }
        let rows = self.table_index(table)?.1.rows.iter();
        Ok(rows
            .filter(|row| match (row.brought(), row.number) {
                (Some(id), _) => brought
                    .iter()
                    .any(|(prefix, number)| *prefix == id.prefix && Some(*number) == id.number),
                (None, number) => number.is_some_and(|number| numbers.contains(&number)),
            })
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
