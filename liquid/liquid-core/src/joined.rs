use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ChangeHash, ObjId, ReadDoc, ScalarValueRef, ValueRef};
use serde::{Deserialize, Serialize};

use crate::database::{Database, Field, NumberFormat, SelectOption};
use crate::sort_key::{Gone, Spot, order};
use crate::template::Names;
use crate::{BlockId, Error, FieldId, FieldKind, Formula, OptionId, Place, RowId};

pub const MAX_VIEW_TABLES: usize = 50;

const TABLES: &str = "tables";
const FIELDS: &str = "fields";
const OPTIONS: &str = "options";
const NAMES: &str = "names";
const SHOWN: &str = "shown";
const VALUES: &str = "values";
const RANKS: &str = "ranks";
pub(crate) const RANKED: &str = "ranks/";

const GROUPS: [&str; 7] = [TABLES, FIELDS, OPTIONS, NAMES, SHOWN, VALUES, RANKS];

const TABLE_COLUMN: &str = "00000000000000000000000000000001";
const TABLE_NAME: &str = "Table";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Rank {
    pub(crate) table: BlockId,
    pub(crate) sort: String,
    pub(crate) row: RowId,
    pub(crate) key: String,
}

impl Rank {
    pub(crate) fn anchor(&self) -> Spot<'_> {
        (Some(&self.sort), self.row.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Joined {
    pub(crate) tables: Vec<BlockId>,
    pub(crate) fields: HashMap<String, FieldId>,
    pub(crate) options: HashMap<String, OptionId>,
    pub(crate) names: HashMap<FieldId, String>,
    pub(crate) shown: HashMap<FieldId, bool>,
    pub(crate) values: HashMap<FieldId, Vec<OptionId>>,
    pub(crate) ranks: HashMap<String, Rank>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinedTables {
    pub tables: Vec<JoinedTable>,
    pub columns: Vec<JoinedColumn>,
    pub incomplete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinedTable {
    pub id: BlockId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinedColumn {
    pub field: Field,
    pub members: Vec<ColumnMember>,
    pub values: Vec<ValueMember>,
    pub shown: bool,
    pub named: bool,
    pub check: bool,
    pub(crate) kind: Option<FieldKind>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ColumnMember {
    pub table: BlockId,
    pub field: FieldId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueMember {
    pub value: OptionId,
    pub table: BlockId,
    pub option: OptionId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRow {
    pub table: BlockId,
    pub row: RowId,
}

impl Joined {
    pub(crate) fn place(&mut self, table: &BlockId, field: &FieldId, column: &FieldId) {
        self.fields
            .insert(key(table, field.as_str()), column.clone());
    }

    pub(crate) fn hold(&mut self, column: &JoinedColumn) {
        for member in &column.members {
            self.fields
                .entry(key(&member.table, member.field.as_str()))
                .or_insert_with(|| column.field.id.clone());
        }
    }

    pub(crate) fn hold_value(&mut self, column: &JoinedColumn, value: &OptionId) {
        for member in column.values.iter().filter(|member| member.value == *value) {
            self.options
                .entry(key(&member.table, member.option.as_str()))
                .or_insert_with(|| value.clone());
        }
    }

    pub(crate) fn of_shown(mut self) -> Self {
        let tables = std::mem::take(&mut self.tables);
        let shown = |table: &str| tables.iter().any(|known| known.as_str() == table);
        let of = |key: &str| key.split_once('/').is_some_and(|(table, _)| shown(table));
        self.fields.retain(|key, _| of(key));
        self.options.retain(|key, _| of(key));
        self.ranks
            .retain(|key, rank| of(key) && shown(rank.table.as_str()));
        self.tables = tables;
        self
    }

    pub(crate) fn renamed(&self, names: &Names) -> Result<Self, Error> {
        let mut renamed = self.clone();
        let entry = |key: &str| {
            let (table, item) = key.split_once('/')?;
            Some(format!("{}/{item}", names.of(table)))
        };
        let new = |table: &BlockId| BlockId::stored(&names.of(table.as_str()));
        renamed.tables = self.tables.iter().map(new).collect();
        renamed.fields = (self.fields.iter())
            .filter_map(|(key, column)| Some((entry(key)?, column.clone())))
            .collect();
        renamed.options = (self.options.iter())
            .filter_map(|(key, value)| Some((entry(key)?, value.clone())))
            .collect();
        let mut near: HashMap<(BlockId, Spot<'_>), Vec<(Gone, Gone)>> = HashMap::new();
        for (key, rank) in &self.ranks {
            let Some((table, row)) = key.split_once('/') else {
                continue;
            };
            if names.keeps_rows(table) && names.keeps_rows(rank.table.as_str()) {
                let spot = |table: &str| (rank.key.clone(), format!("{row}/{table}"));
                let spots = (spot(table), spot(&names.of(table)));
                let anchor = (new(&rank.table), rank.anchor());
                near.entry(anchor).or_default().push(spots);
            }
        }
        renamed.ranks.clear();
        for ((table, (sort, anchor)), mut placed) in near {
            placed.sort_by(|(one, _), (other, _)| order(one, other));
            let ordered = placed.is_sorted_by(|(_, one), (_, other)| order(one, other).is_le());
            let mut last: Option<String> = None;
            for (_, (kept, id)) in placed {
                let key = match ordered {
                    true => kept,
                    false => crate::sort_key::between(last.as_deref(), None)?,
                };
                last = Some(key.clone());
                let rank = Rank {
                    table: table.clone(),
                    sort: sort.unwrap_or_default().to_owned(),
                    row: RowId::stored(anchor),
                    key,
                };
                let (row, own) = id.split_once('/').ok_or(Error::NotFound)?;
                renamed.ranks.insert(format!("{own}/{row}"), rank);
            }
        }
        Ok(renamed)
    }

    pub(crate) fn anchors(&self, at: &ViewRow) -> bool {
        self.ranks
            .values()
            .any(|rank| rank.table == at.table && rank.row == at.row)
    }

    pub(crate) fn rank(&self, at: &ViewRow) -> Option<&Rank> {
        self.ranks
            .get(&key(&at.table, at.row.as_str()))
            .filter(|rank| self.tables.contains(&rank.table))
    }

    pub(crate) fn move_after(
        &mut self,
        moved: &ViewRow,
        after: Option<(&ViewRow, String)>,
    ) -> Result<(), Error> {
        let start = RowId::stored("");
        let known = after.as_ref().and_then(|(after, _)| self.rank(after));
        let (table, sort, row) = match (known, &after) {
            (Some(rank), _) => (rank.table.clone(), rank.sort.clone(), rank.row.clone()),
            (None, Some((after, sort))) => (after.table.clone(), sort.clone(), after.row.clone()),
            (None, None) => (
                self.tables.first().ok_or(Error::NotFound)?.clone(),
                String::new(),
                start,
            ),
        };
        let place = known
            .and(after)
            .map(|(after, _)| ranked_as(&after.table, &after.row));
        let own = key(&moved.table, moved.row.as_str());
        let mut near: Vec<Gone> = self
            .ranks
            .iter()
            .filter(|(id, rank)| **id != own && rank.table == table && rank.row == row)
            .filter_map(|(id, rank)| {
                let (table, row) = id.split_once('/')?;
                Some((rank.key.clone(), format!("{row}/{table}")))
            })
            .collect();
        near.sort_unstable_by(order);
        let place = place.as_deref().map_or(Place::First, Place::After);
        let between = crate::sort_key::at(&near, &[], place)?;
        self.ranks.insert(
            own,
            Rank {
                table,
                sort,
                row,
                key: between,
            },
        );
        Ok(())
    }
}

impl JoinedTables {
    pub(crate) fn column(&self, column: &FieldId) -> Result<&JoinedColumn, Error> {
        self.columns
            .iter()
            .find(|known| known.field.id == *column)
            .ok_or(Error::NotFound)
    }

    pub(crate) fn free_column(&self, table: &BlockId, field: &FieldId) -> FieldId {
        let mut id = own_column(table, field);
        while self.column(&id).is_ok_and(|column| {
            column
                .members
                .iter()
                .any(|member| member.table != *table || member.field != *field)
        }) {
            id = FieldId::stored(&next(id.as_str()));
        }
        id
    }

    pub(crate) fn free_value(&self, table: &BlockId, option: &OptionId) -> OptionId {
        let mut id = own_value(table, option);
        while self
            .columns
            .iter()
            .flat_map(|column| &column.values)
            .any(|value| value.value == id && (value.table != *table || value.option != *option))
        {
            id = OptionId::stored(&next(id.as_str()));
        }
        id
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Member {
    pub(crate) id: BlockId,
    pub(crate) name: String,
    pub(crate) database: Arc<Database>,
    pub(crate) hidden: Vec<FieldId>,
}

pub(crate) fn table_column() -> FieldId {
    FieldId::stored(TABLE_COLUMN)
}

pub(crate) fn ranked_as(table: &BlockId, row: &RowId) -> String {
    format!("{row}/{table}")
}

pub(crate) fn key(table: &BlockId, item: &str) -> String {
    format!("{table}/{item}")
}

fn own(table: &BlockId, item: &str) -> String {
    match (
        u128::from_str_radix(table.as_str(), 16),
        u128::from_str_radix(item, 16),
    ) {
        (Ok(table), Ok(item)) => format!("{:032x}", table ^ item),
        _ => key(table, item),
    }
}

fn next(id: &str) -> String {
    match u128::from_str_radix(id, 16) {
        Ok(id) => format!("{:032x}", id.wrapping_add(1)),
        Err(_) => format!("{id}+"),
    }
}

pub(crate) fn own_column(table: &BlockId, field: &FieldId) -> FieldId {
    FieldId::stored(&own(table, field.as_str()))
}

pub(crate) fn own_value(table: &BlockId, option: &OptionId) -> OptionId {
    OptionId::stored(&own(table, option.as_str()))
}

pub(crate) fn plain(name: &str) -> String {
    name.trim().to_lowercase()
}

fn strings(doc: &AutoCommit, view: &ObjId, name: &str) -> Vec<(String, String)> {
    doc.map_range(view, within(name))
        .filter_map(|item| match item.value {
            ValueRef::Scalar(ScalarValueRef::Str(value)) => {
                Some((item.key.split_once('/')?.1.to_owned(), value.to_string()))
            }
            _ => None,
        })
        .collect()
}

fn within(name: &str) -> Range<String> {
    format!("{name}/")..format!("{name}0")
}

pub(crate) fn tables_of(doc: &AutoCommit, view: &ObjId) -> impl Iterator<Item = String> {
    doc.map_range(view, within(TABLES))
        .filter_map(|item| Some(item.key.split_once('/')?.1.to_owned()))
}

pub(crate) fn tables_at(
    doc: &AutoCommit,
    view: &ObjId,
    at: &[ChangeHash],
) -> impl Iterator<Item = String> {
    doc.map_range_at(view, within(TABLES), at)
        .filter_map(|item| Some(item.key.split_once('/')?.1.to_owned()))
}

pub(crate) fn read(doc: &AutoCommit, view: &ObjId) -> Option<Joined> {
    let mut tables = strings(doc, view, TABLES);
    if tables.is_empty() {
        return None;
    }
    tables.sort_by(|(a, x), (b, y)| (x, a).cmp(&(y, b)));
    fn parsed<T: serde::de::DeserializeOwned>(
        entries: Vec<(String, String)>,
    ) -> impl Iterator<Item = (String, T)> {
        entries
            .into_iter()
            .filter_map(|(key, json)| Some((key, serde_json::from_str(&json).ok()?)))
    }
    let column = |key: String| FieldId::stored(&key);
    Some(Joined {
        tables: tables
            .iter()
            .map(|(table, _)| BlockId::stored(table))
            .collect(),
        fields: strings(doc, view, FIELDS)
            .into_iter()
            .map(|(key, column)| (key, FieldId::stored(&column)))
            .collect(),
        options: strings(doc, view, OPTIONS)
            .into_iter()
            .map(|(key, value)| (key, OptionId::stored(&value)))
            .collect(),
        names: strings(doc, view, NAMES)
            .into_iter()
            .map(|(key, name)| (column(key), name))
            .collect(),
        shown: parsed(strings(doc, view, SHOWN))
            .map(|(key, shown)| (column(key), shown))
            .collect(),
        values: parsed(strings(doc, view, VALUES))
            .map(|(key, order)| (column(key), order))
            .collect(),
        ranks: parsed(strings(doc, view, RANKS)).collect(),
    })
}

fn put(
    doc: &mut AutoCommit,
    view: &ObjId,
    name: &str,
    before: &HashMap<String, String>,
    after: &HashMap<String, String>,
) -> Result<(), Error> {
    let mut keys: Vec<&String> = before.keys().chain(after.keys()).collect();
    keys.sort();
    keys.dedup();
    for key in keys {
        match after.get(key) {
            Some(value) if before.get(key) != Some(value) => {
                doc.put(view, format!("{name}/{key}"), value.as_str())?;
            }
            None => doc.delete(view, format!("{name}/{key}"))?,
            _ => {}
        }
    }
    Ok(())
}

type Entries = HashMap<String, String>;

fn stored(joined: &Joined) -> Result<[(&'static str, Entries); 6], Error> {
    fn encoded<K: ToString, V: Serialize>(
        map: &HashMap<K, V>,
    ) -> Result<HashMap<String, String>, Error> {
        map.iter()
            .map(|(key, value)| {
                let json = serde_json::to_string(value).map_err(|_| Error::WrongKind)?;
                Ok((key.to_string(), json))
            })
            .collect()
    }
    let texts = |map: &HashMap<FieldId, String>| {
        map.iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect()
    };
    Ok([
        (
            FIELDS,
            joined
                .fields
                .iter()
                .map(|(key, column)| (key.clone(), column.to_string()))
                .collect(),
        ),
        (
            OPTIONS,
            joined
                .options
                .iter()
                .map(|(key, value)| (key.clone(), value.to_string()))
                .collect(),
        ),
        (NAMES, texts(&joined.names)),
        (SHOWN, encoded(&joined.shown)?),
        (VALUES, encoded(&joined.values)?),
        (RANKS, encoded(&joined.ranks)?),
    ])
}

pub(crate) fn write(
    doc: &mut AutoCommit,
    view: &ObjId,
    before: Option<&Joined>,
    after: &Joined,
) -> Result<(), Error> {
    let none = Joined::default();
    let was = stored(before.unwrap_or(&none))?;
    for ((name, before), (_, after)) in was.iter().zip(&stored(after)?) {
        put(doc, view, name, before, after)?;
    }
    if before.is_some_and(|before| before.tables == after.tables) {
        return Ok(());
    }
    let held: HashMap<String, String> = strings(doc, view, TABLES).into_iter().collect();
    let kept: Vec<(BlockId, String)> = after
        .tables
        .iter()
        .filter_map(|table| Some((table.clone(), held.get(table.as_str())?.clone())))
        .collect();
    let ordered = kept.windows(2).all(|pair| pair[0].1 < pair[1].1);
    let mut sorts: Vec<Gone> = Vec::new();
    if ordered {
        sorts.extend(
            kept.into_iter()
                .map(|(table, sort)| (sort, table.to_string())),
        );
    }
    for (at, table) in after.tables.iter().enumerate() {
        if sorts
            .get(at)
            .is_some_and(|(_, known)| known == table.as_str())
        {
            continue;
        }
        let place = match at.checked_sub(1) {
            Some(above) => Place::After(after.tables[above].as_str()),
            None => Place::First,
        };
        let sort = crate::sort_key::at(&sorts, &[], place)?;
        sorts.insert(at, (sort, table.to_string()));
    }
    let sorts = sorts
        .into_iter()
        .map(|(sort, table)| (table, sort))
        .collect();
    put(doc, view, TABLES, &held, &sorts)
}

pub(crate) fn clear(doc: &mut AutoCommit, view: &ObjId) -> Result<(), Error> {
    for name in GROUPS {
        for (key, _) in strings(doc, view, name) {
            doc.delete(view, format!("{name}/{key}"))?;
        }
    }
    Ok(())
}

fn result(field: &Field, database: &Database) -> Option<FieldKind> {
    if field.kind != FieldKind::Formula {
        return Some(field.kind);
    }
    Formula::parse(&field.formula).ok()?.kind(&|id| {
        database
            .fields
            .iter()
            .find(|known| known.id.as_str() == id)
            .map(|known| known.kind)
    })
}

struct Building {
    id: FieldId,
    kind: Option<FieldKind>,
    members: Vec<(usize, usize)>,
    placed: bool,
}

impl Building {
    fn takes(&self, table: usize, kind: Option<FieldKind>) -> bool {
        self.kind == kind && self.members.iter().all(|(member, _)| *member != table)
    }
}

struct Columns<'a> {
    tables: &'a [Member],
    built: Vec<Building>,
}

impl Columns<'_> {
    fn field(&self, (table, field): (usize, usize)) -> &Field {
        &self.tables[table].database.fields[field]
    }

    fn kind(&self, at: (usize, usize)) -> Option<FieldKind> {
        result(self.field(at), &self.tables[at.0].database)
    }

    fn named(&self, column: &Building, name: &str) -> bool {
        column
            .members
            .iter()
            .any(|member| plain(&self.field(*member).name) == name)
    }

    fn alone(&mut self, at: (usize, usize), placed: bool) {
        let mut id = own_column(&self.tables[at.0].id, &self.field(at).id);
        while self.built.iter().any(|column| column.id == id) {
            id = FieldId::stored(&next(id.as_str()));
        }
        let kind = self.kind(at);
        self.built.push(Building {
            id,
            kind,
            members: vec![at],
            placed,
        });
    }

    fn place(&mut self, joined: &Joined) {
        let mut waiting = Vec::new();
        let mut misfits = Vec::new();
        let mut placed: Vec<(FieldId, Vec<(usize, usize)>)> = Vec::new();
        for (table, member) in self.tables.iter().enumerate() {
            let title = member.database.title_at();
            for (field, known) in member.database.fields.iter().enumerate() {
                if Some(field) == title {
                    continue;
                }
                match joined.fields.get(&key(&member.id, known.id.as_str())) {
                    Some(column) => match placed.iter_mut().find(|(id, _)| id == column) {
                        Some((_, members)) => members.push((table, field)),
                        None => placed.push((column.clone(), vec![(table, field)])),
                    },
                    None => waiting.push((table, field)),
                }
            }
        }
        for (id, members) in placed {
            if self.built.iter().any(|column| column.id == id) {
                misfits.extend(members);
                continue;
            }
            let owner = members
                .iter()
                .copied()
                .find(|&(table, field)| {
                    let field = &self.tables[table].database.fields[field].id;
                    *field == id || own_column(&self.tables[table].id, field) == id
                })
                .unwrap_or(members[0]);
            let mut column = Building {
                id,
                kind: self.kind(owner),
                members: vec![owner],
                placed: true,
            };
            for member in members {
                if member == owner {
                    continue;
                }
                if column.takes(member.0, self.kind(member)) {
                    column.members.push(member);
                } else {
                    misfits.push(member);
                }
            }
            column.members.sort_unstable();
            self.built.push(column);
        }
        for member in misfits {
            self.alone(member, false);
        }
        for member in waiting {
            let name = plain(&self.field(member).name);
            let kind = self.kind(member);
            let own = own_column(&self.tables[member.0].id, &self.field(member).id);
            let joining = (1..self.built.len()).find(|&at| {
                let column = &self.built[at];
                !joined.names.contains_key(&own)
                    && column.takes(member.0, kind)
                    && self.named(column, &name)
            });
            match joining {
                Some(at) => {
                    self.built[at].members.push(member);
                    self.built[at].members.sort_unstable();
                }
                None => self.alone(member, false),
            }
        }
    }

    fn clashes(&self, column: &Building) -> bool {
        !column.placed
            && column.members.iter().any(|member| {
                let name = plain(&self.field(*member).name);
                self.built[1..].iter().any(|other| {
                    other.members < column.members
                        && other.kind != column.kind
                        && self.named(other, &name)
                })
            })
    }
}

fn title_column(joined: &Joined, tables: &[Member]) -> Option<Building> {
    let firsts: Vec<(&BlockId, &FieldId)> = tables
        .iter()
        .filter_map(|member| Some((&member.id, &member.database.title()?.id)))
        .collect();
    let (table, field) = firsts.first()?;
    let id = firsts
        .iter()
        .find_map(|(table, field)| joined.fields.get(&key(table, field.as_str())))
        .cloned()
        .unwrap_or_else(|| own_column(table, field));
    Some(Building {
        id,
        kind: None,
        members: tables
            .iter()
            .enumerate()
            .filter_map(|(at, member)| Some((at, member.database.title_at()?)))
            .collect(),
        placed: true,
    })
}

fn values_of(
    joined: &Joined,
    members: &[(&Member, &Field)],
    column: &FieldId,
    taken: &mut HashSet<OptionId>,
) -> (Vec<SelectOption>, Vec<ValueMember>) {
    let mut groups: Vec<SelectOption> = Vec::new();
    let mut found = Vec::new();
    let mut here: HashSet<OptionId> = HashSet::new();
    let placements: Vec<(&Member, &SelectOption, Option<&OptionId>)> = members
        .iter()
        .flat_map(|(member, field)| {
            field.options.iter().map(|option| {
                let placed = joined.options.get(&key(&member.id, option.id.as_str()));
                (*member, option, placed.filter(|id| !taken.contains(*id)))
            })
        })
        .collect();
    let group = |id: &OptionId, option: &SelectOption| SelectOption {
        id: id.clone(),
        ..option.clone()
    };
    for (member, option, placed) in &placements {
        let Some(id) = placed else {
            continue;
        };
        let owner = **id == option.id || own_value(&member.id, &option.id) == **id;
        if here.insert((*id).clone()) {
            groups.push(group(id, option));
        } else if owner && let Some(known) = groups.iter_mut().find(|known| known.id == **id) {
            *known = group(id, option);
        }
    }
    for (member, option, placed) in placements {
        let id = match placed {
            Some(id) => id.clone(),
            None => {
                let name = plain(&option.name);
                match groups.iter().find(|known| plain(&known.name) == name) {
                    Some(known) => known.id.clone(),
                    None => {
                        let mut id = own_value(&member.id, &option.id);
                        while taken.contains(&id) || here.contains(&id) {
                            id = OptionId::stored(&next(id.as_str()));
                        }
                        here.insert(id.clone());
                        groups.push(group(&id, option));
                        id
                    }
                }
            }
        };
        found.push(ValueMember {
            value: id,
            table: member.id.clone(),
            option: option.id.clone(),
        });
    }
    if let Some(order) = joined.values.get(column) {
        groups.sort_by_key(|group| {
            order
                .iter()
                .position(|id| *id == group.id)
                .unwrap_or(order.len())
        });
    }
    taken.extend(here);
    (groups, found)
}

fn table_field(joined: &Joined, tables: &[Member]) -> JoinedColumn {
    JoinedColumn {
        field: Field {
            id: table_column(),
            name: TABLE_NAME.to_owned(),
            kind: FieldKind::Select,
            options: tables
                .iter()
                .enumerate()
                .map(|(at, table)| SelectOption {
                    id: OptionId::stored(table.id.as_str()),
                    name: table.name.clone(),
                    color: (at % 10) as u8,
                })
                .collect(),
            formula: String::new(),
            format: NumberFormat::default(),
            link: None,
            prefix: String::new(),
            former: Vec::new(),
            brought: Vec::new(),
            several: false,
            found: false,
        },
        members: Vec::new(),
        values: Vec::new(),
        shown: joined.shown.get(&table_column()).copied().unwrap_or(true),
        named: true,
        check: false,
        kind: None,
    }
}

pub(crate) fn resolve(joined: &Joined, tables: &[Member], incomplete: bool) -> JoinedTables {
    let mut columns = Columns {
        tables,
        built: title_column(joined, tables).into_iter().collect(),
    };
    columns.place(joined);
    let order = |column: &Building| column.members.first().copied();
    let mut at: Vec<usize> = (0..columns.built.len()).collect();
    if let Some(rest) = at.get_mut(1..) {
        rest.sort_by_key(|&at| order(&columns.built[at]));
    }
    let mut taken = HashSet::new();
    let mut found: Vec<JoinedColumn> = Vec::new();
    for (nth, column) in at.iter().map(|&at| &columns.built[at]).enumerate() {
        let members: Vec<(&Member, &Field)> = column
            .members
            .iter()
            .map(|&member| (&tables[member.0], columns.field(member)))
            .collect();
        let head = members
            .iter()
            .find(|(table, field)| {
                field.id == column.id || own_column(&table.id, &field.id) == column.id
            })
            .or(members.first());
        let Some((_, head)) = head else {
            continue;
        };
        let kind = match column.kind {
            _ if nth == 0 => head.kind,
            Some(kind) if members.iter().any(|(_, field)| field.kind == kind) => kind,
            _ => FieldKind::Formula,
        };
        let (options, values) = if kind == FieldKind::Select {
            values_of(joined, &members, &column.id, &mut taken)
        } else {
            (Vec::new(), Vec::new())
        };
        let name = joined.names.get(&column.id);
        found.push(JoinedColumn {
            field: Field {
                id: column.id.clone(),
                name: name.unwrap_or(&head.name).clone(),
                kind,
                options,
                formula: String::new(),
                format: head.format.clone(),
                link: None,
                prefix: String::new(),
                former: Vec::new(),
                brought: Vec::new(),
                several: members.iter().any(|(_, field)| field.several),
                found: false,
            },
            members: members
                .iter()
                .map(|(table, field)| ColumnMember {
                    table: table.id.clone(),
                    field: field.id.clone(),
                })
                .collect(),
            values,
            shown: nth == 0 || joined.shown.get(&column.id).copied().unwrap_or(false),
            named: name.is_some(),
            check: nth > 0 && columns.clashes(column),
            kind: column.kind,
        });
        if nth == 0 {
            found.push(table_field(joined, tables));
        }
    }
    unlike(&mut found, tables);
    JoinedTables {
        tables: tables
            .iter()
            .map(|table| JoinedTable {
                id: table.id.clone(),
                name: table.name.clone(),
            })
            .collect(),
        columns: found,
        incomplete,
    }
}

pub(crate) fn single(table: &Member) -> JoinedTables {
    JoinedTables {
        tables: vec![JoinedTable {
            id: table.id.clone(),
            name: table.name.clone(),
        }],
        columns: table
            .database
            .fields
            .iter()
            .map(|field| JoinedColumn {
                field: field.clone(),
                members: vec![ColumnMember {
                    table: table.id.clone(),
                    field: field.id.clone(),
                }],
                values: field
                    .options
                    .iter()
                    .map(|option| ValueMember {
                        value: option.id.clone(),
                        table: table.id.clone(),
                        option: option.id.clone(),
                    })
                    .collect(),
                shown: true,
                named: true,
                check: false,
                kind: Some(field.kind),
            })
            .collect(),
        incomplete: false,
    }
}

fn unlike(columns: &mut [JoinedColumn], tables: &[Member]) {
    let mut known: HashSet<String> = columns
        .iter()
        .filter(|column| column.named)
        .map(|column| plain(&column.field.name))
        .collect();
    for column in columns.iter_mut().filter(|column| !column.named) {
        let name = column.field.name.clone();
        let table = column
            .members
            .first()
            .and_then(|member| tables.iter().find(|table| table.id == member.table))
            .map_or("", |table| table.name.as_str());
        let mut shown = name.clone();
        let mut nth = 1;
        while !known.insert(plain(&shown)) {
            shown = match nth {
                1 => format!("{name} ({table})"),
                nth => format!("{name} ({table} {nth})"),
            };
            nth += 1;
        }
        column.field.name = shown;
    }
}
