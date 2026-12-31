use crate::address_kind::AddressKind;
use crate::database::{self, convertible};
use crate::database_query::search_rows;
use crate::paste_fit::{Column, Fit, Orders};
use crate::store::Store;
use crate::table_paste::numbered_name;
use crate::table_range::{own_given, unique_name};
use crate::values::{holds_values, join_names, split_names};
use crate::{
    Actor, Applied, BlockId, Cell, Error, Field, FieldChange, FieldId, FieldKind, FoundKind, Given,
    Mutation, NewOption, NumberFormat, Origin, Permission, Region, Request, RowChange, RowCount,
    RowId, TableChange, Workspace, find_kind,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewField {
    pub field: FieldId,
    pub name: String,
    pub applied: Applied,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    pub turned: Option<(FieldKind, NumberFormat)>,
    pub first: bool,
    pub applied: Option<Applied>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TypedCell {
    pub table: BlockId,
    pub row: RowId,
    pub field: FieldId,
    pub text: String,
}

const SHOWN_KEPT: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Conversion {
    pub values: usize,
    pub fitting: usize,
    pub kept: Vec<String>,
}

fn change_of(field: &Field, found: FoundKind, formula: String) -> FieldChange {
    FieldChange {
        field: field.id.clone(),
        added: false,
        name: field.name.clone(),
        kind: found.kind,
        several: found.several,
        format: found.format,
        link: None,
        formula,
        found: true,
    }
}

pub(crate) fn read_as(
    given: &Given,
    (kind, format): (FieldKind, &NumberFormat),
    orders: &Orders,
    region: &Region,
) -> Option<Cell> {
    match kind {
        FieldKind::Text => {
            let address = format.address();
            let fits = address.is_none() || AddressKind::guessed(&given.text) == address;
            fits.then(|| Cell::Text(given.text.clone()))
        }
        FieldKind::Number => {
            let read = region.number(given, orders.number);
            let fits = read.filter(|read| !orders.other_currency(&read.style, &format.style));
            fits.map(|read| Cell::Number(read.number))
        }
        FieldKind::Date => region.day(given, orders.day, true).map(Cell::Date),
        FieldKind::Checkbox => {
            let tick = given.filled().and_then(|text| region.tick(text));
            tick.map(|tick| Cell::Checkbox(tick.ticked()))
        }
        _ => None,
    }
}

fn as_shown(mut given: Given) -> Given {
    if let Some(Cell::Options(_) | Cell::Links(_)) = given.own
        && let [name] = &split_names(&given.text)[..]
        && join_names([name.as_str()]) == given.text
    {
        given.text = name.clone();
    }
    given
}

struct Read {
    format: NumberFormat,
    options: Vec<NewOption>,
    rows: Vec<RowChange>,
}

fn converted(
    field: &FieldId,
    row: RowId,
    cell: Cell,
    outside: Option<crate::Outside>,
) -> RowChange {
    RowChange {
        kept: true,
        outside: outside.filter(|_| cell.keeps_copied_text()),
        ..RowChange::of(row, vec![(field.clone(), cell)])
    }
}

fn starts_with(text: &[char], name: &str) -> Option<usize> {
    let mut length = 0;
    for letter in name.chars() {
        let same = text.get(length)?.to_lowercase().eq(letter.to_lowercase());
        same.then(|| length += 1)?;
    }
    let ends = text.get(length).is_none_or(|next| !in_word(*next));
    (length > 0 && ends).then_some(length)
}

fn in_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

const SIGNS: &str = "+-*/^&=<>(),;.%!|";

fn is_name(name: &str) -> bool {
    let tells = |it: char| !(it.is_ascii_digit() || it.is_whitespace() || SIGNS.contains(it));
    !name.starts_with(|first| SIGNS.contains(first)) && name.contains(tells)
}

fn with_fields(formula: &str, fields: &[Field], own: &FieldId) -> String {
    let named = |field: &&Field| {
        let name = field.name.trim();
        field.id != *own && name.parse::<f64>().is_err() && is_name(name)
    };
    let mut fields: Vec<&Field> = fields.iter().filter(named).collect();
    fields.sort_by_key(|field| std::cmp::Reverse(field.name.trim().chars().count()));
    let text: Vec<char> = formula.trim().chars().collect();
    let mut made = String::new();
    let mut at = 0;
    while let Some(&letter) = text.get(at) {
        let closing = match letter {
            '"' => Some('"'),
            '{' => Some('}'),
            _ => None,
        };
        let kept = if let Some(closing) = closing {
            let rest = text[at + 1..].iter().position(|next| *next == closing);
            rest.map_or(text.len() - at, |rest| rest + 2)
        } else {
            let found = fields.iter().find_map(|field| {
                let length = starts_with(&text[at..], field.name.trim())?;
                let mut after = text[at + length..].iter().filter(|next| **next != ' ');
                (after.next() != Some(&'(')).then_some((length, &field.id))
            });
            if let Some((length, field)) = found {
                made.push_str(&format!("{{{}}}", field.as_str()));
                at += length;
                continue;
            }
            let word = text[at..].iter().take_while(|next| in_word(**next)).count();
            word.max(1)
        };
        made.extend(&text[at..at + kept]);
        at += kept;
    }
    made
}

impl<S: Store> Workspace<S> {
    pub fn add_found_field(
        &mut self,
        actor: Actor,
        origin: Origin,
        table: &BlockId,
    ) -> Result<NewField, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let taken: Vec<&str> = database.fields.iter().map(|it| it.name.as_str()).collect();
        let name = unique_name(&taken, &numbered_name(taken.len()));
        let field = FieldId::new()?;
        let change = FieldChange {
            field: field.clone(),
            added: true,
            name: name.clone(),
            kind: FieldKind::Text,
            several: false,
            format: NumberFormat::default(),
            link: None,
            formula: String::new(),
            found: true,
        };
        let applied = self.change_tables(
            actor,
            origin,
            vec![TableChange {
                fields: vec![change],
                ..TableChange::of(table.clone())
            }],
        )?;
        Ok(NewField {
            field,
            name,
            applied,
        })
    }

    pub fn choose_found_kind(
        &mut self,
        actor: Actor,
        origin: Origin,
        table: &BlockId,
        field: &FieldId,
        (kind, address): (FieldKind, Option<AddressKind>),
        region: &Region,
    ) -> Result<Applied, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let field = database.field(field)?;
        if !field.found || address.is_some() && kind != FieldKind::Text {
            return Err(Error::WrongKind);
        }
        let same = kind == field.kind;
        let several = match (holds_values(kind), holds_values(field.kind)) {
            (true, true) => field.several,
            (true, false) => kind == FieldKind::Link,
            _ => false,
        };
        let Read {
            format,
            options,
            rows,
        } = match convertible(kind) && field.kind != FieldKind::File && !same {
            true => self.read_found(table, field, (kind, several), region)?,
            false => Read {
                format: field.format.clone(),
                options: Vec::new(),
                rows: Vec::new(),
            },
        };
        let change = FieldChange {
            kind,
            several,
            added: false,
            found: false,
            field: field.id.clone(),
            name: if kind.from_history()
                && field
                    .name
                    .strip_prefix("Column ")
                    .is_some_and(|s| s.parse::<usize>().is_ok())
            {
                database::kind_label(kind)
            } else {
                field.name.clone()
            },
            format: match (address, kind) {
                (Some(address), _) => NumberFormat::of_address(address),
                (None, FieldKind::Text) => NumberFormat::default(),
                (None, _) => format.fitting(kind),
            },
            link: field.link.clone().filter(|_| same),
            formula: match same {
                true => field.formula.clone(),
                false => String::new(),
            },
        };
        let tables = vec![TableChange {
            fields: vec![change],
            options,
            rows,
            ..TableChange::of(table.clone())
        }];
        self.change_tables(actor, origin, tables)
    }

    pub fn convert_field(
        &mut self,
        actor: Actor,
        origin: Origin,
        table: &BlockId,
        field: &FieldId,
        (to, address): ((FieldKind, bool), Option<AddressKind>),
        region: &Region,
    ) -> Result<Applied, Error> {
        let field = self.converting(table, field, to)?;
        if address.is_some() && to.0 != FieldKind::Text {
            return Err(Error::WrongKind);
        }
        if field.kind == to.0 {
            return self.show_address(actor, origin, table, &field, address);
        }
        let read = self.read_found(table, &field, to, region)?;
        let found = FoundKind {
            several: to.1,
            format: address.map_or(read.format, NumberFormat::of_address),
            ..to.0.into()
        };
        let change = FieldChange {
            found: false,
            ..change_of(&field, found, String::new())
        };
        let tables = vec![TableChange {
            fields: vec![change],
            options: read.options,
            rows: read.rows,
            count: Some(RowCount::default()),
            ..TableChange::of(table.clone())
        }];
        self.change_tables(actor, origin, tables)
    }

    fn show_address(
        &mut self,
        actor: Actor,
        origin: Origin,
        table: &BlockId,
        field: &Field,
        address: Option<AddressKind>,
    ) -> Result<Applied, Error> {
        if field.format.address() == address {
            return Err(Error::NoChange);
        }
        let (block, field) = (table.clone(), field.id.clone());
        let mutation = match address {
            Some(address) => Mutation::SetFieldAddress {
                block,
                field,
                address,
            },
            None => Mutation::SetFieldKind {
                block,
                field,
                kind: FieldKind::Text,
                several: false,
            },
        };
        self.apply(Request {
            actor,
            origin,
            mutation,
        })
    }

    pub fn conversion(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        to: (FieldKind, bool),
        region: &Region,
    ) -> Result<Conversion, Error> {
        let field = self.converting(table, field, to)?;
        let read = self.read_found(table, &field, to, region)?;
        let mut told = Conversion::default();
        for (_, cell) in read.rows.into_iter().flat_map(|row| row.cells) {
            told.values += usize::from(cell != Cell::Empty);
            match cell {
                Cell::Empty => {}
                Cell::Text(text) if to.0 != FieldKind::Text => {
                    if told.kept.len() < SHOWN_KEPT && !told.kept.contains(&text) {
                        told.kept.push(text);
                    }
                }
                _ => told.fitting += 1,
            }
        }
        Ok(told)
    }

    fn converting(
        &mut self,
        table: &BlockId,
        field: &FieldId,
        (to, several): (FieldKind, bool),
    ) -> Result<Field, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let field = database.field(field)?;
        let fits = convertible(field.kind) && convertible(to);
        if !fits || several && to != FieldKind::Select {
            return Err(Error::WrongKind);
        }
        Ok(field.clone())
    }

    fn said_in(
        &mut self,
        table: &BlockId,
        field: &Field,
        region: &Region,
    ) -> Result<Vec<(RowId, Given)>, Error> {
        let (_, index) = self.table_index(table)?;
        let mut rows = search_rows(index, &[&field.id], None);
        let origins = match field.kind {
            FieldKind::Link | FieldKind::Formula => self.shown_origins(
                &Permission::Owner,
                table,
                &mut rows,
                std::slice::from_ref(&field.id),
            )?,
            _ => Default::default(),
        };
        let said = rows.into_iter().filter_map(|row| {
            let mut given = own_given(field, &row, region);
            given.outside = origins.displayed(&row.id, &field.id);
            if let Some(number) = given.own_number() {
                let number = match field.kind {
                    FieldKind::Formula if number.fract() != 0.0 => crate::formula::round15(number),
                    _ => number,
                };
                given.own = Some(Cell::Number(number));
                given.text = region.whole(number, &field.format);
            }
            let held = row.cell(&field.id).is_some() || !given.text.is_empty();
            held.then_some((row.id, given))
        });
        Ok(said.collect())
    }

    fn read_found(
        &mut self,
        table: &BlockId,
        field: &Field,
        (to, several): (FieldKind, bool),
        region: &Region,
    ) -> Result<Read, Error> {
        let said = self.said_in(table, field, region)?;
        if to == FieldKind::Select {
            return self.said_options(table, field, several, said);
        }
        let said: Vec<_> = said
            .into_iter()
            .map(|(row, given)| (row, as_shown(given)))
            .collect();
        let texts = said.iter().map(|(_, given)| Given::text(&given.text));
        let texts: Vec<Given> = texts.collect();
        let known: Vec<&Given> = texts.iter().collect();
        let orders = Orders::of(&known, region).in_region(&known, region);
        let numbers = texts
            .iter()
            .filter(|it| region.number(it, orders.number).is_some());
        let found = find_kind(&numbers.cloned().collect::<Vec<_>>(), region, &[]);
        let format = match to == FieldKind::Number && found.kind == to {
            true if field.kind != FieldKind::Formula => found.format,
            _ => field.format.clone().fitting(to),
        };
        let cells = said.into_iter().zip(&texts).map(|((row, given), text)| {
            let own = match (&given.own, to) {
                (Some(Cell::Number(number)), FieldKind::Number) => Some(Cell::Number(*number)),
                (Some(Cell::Number(number)), FieldKind::Checkbox) if !field.found => {
                    Some(Cell::Checkbox(*number != 0.0))
                }
                (Some(Cell::Checkbox(true)), FieldKind::Number) if !field.found => {
                    Some(Cell::Number(1.0))
                }
                _ if text.filled().is_none() => Some(Cell::Empty),
                _ => read_as(text, (to, &format), &orders, region),
            };
            converted(
                &field.id,
                row,
                own.unwrap_or(Cell::Text(given.text)),
                given.outside,
            )
        });
        Ok(Read {
            rows: cells.collect(),
            options: Vec::new(),
            format,
        })
    }

    fn said_options(
        &mut self,
        table: &BlockId,
        field: &Field,
        several: bool,
        said: Vec<(RowId, Given)>,
    ) -> Result<Read, Error> {
        let options = database::options_of(self.table_doc(table)?, table, &field.id)?;
        let known = Field {
            several,
            options,
            ..field.clone()
        };
        let mut column = Column::of(0, known, false);
        let mut cells = Vec::with_capacity(said.len());
        for (row, given) in said {
            match column.select(&given, true)? {
                Fit::Cell(cell) => cells.push(converted(&field.id, row, cell, given.outside)),
                _ => return Err(Error::TooMany),
            }
        }
        Ok(Read {
            format: column.field.format,
            options: column.options,
            rows: cells,
        })
    }

    pub fn type_found(
        &mut self,
        actor: Actor,
        origin: Origin,
        typed: &TypedCell,
        region: &Region,
    ) -> Result<Typed, Error> {
        let TypedCell { table, row, .. } = typed;
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let field = database.field(&typed.field)?;
        if !field.found || field.kind == FieldKind::File {
            return Err(Error::WrongKind);
        }
        let (_, index) = self.table_index(table)?;
        let known = index.positions.get(row).ok_or(Error::NotFound)?;
        let others = || {
            let others = index.rows.iter().enumerate();
            let others = others.filter(|(at, _)| at != known);
            others.filter_map(|(_, other)| {
                let cell = other.cells.get(field.id.as_str())?;
                (*cell != Cell::Empty).then_some((&other.id, cell))
            })
        };
        let alone = others().next().is_none();
        let given = Given::text(typed.text.clone());
        let orders = Orders::of(&[&given], region);
        let read =
            |found: &FoundKind| read_as(&given, (found.kind, &found.format), &orders, region);
        let text = given.filled();
        let (change, cell) = match (text, typed.text.trim_start().strip_prefix('=')) {
            (None, _) => (None, Cell::Empty),
            (Some(_), Some(formula)) if alone => {
                let formula = with_fields(formula, &database.fields, &field.id);
                let change = change_of(field, FieldKind::Formula.into(), formula);
                (Some(change), Cell::Empty)
            }
            (Some(_), _) if alone => {
                let found = find_kind(std::slice::from_ref(&given), region, &[]);
                let cell = read(&found);
                let same = found.kind == field.kind && found.format == field.format;
                let change = (!same).then(|| change_of(field, found, String::new()));
                (
                    change,
                    cell.unwrap_or_else(|| Cell::Text(typed.text.clone())),
                )
            }
            (Some(_), _) => {
                let held = FoundKind {
                    format: field.format.clone(),
                    ..field.kind.into()
                };
                match read(&held) {
                    Some(cell) => (None, cell),
                    None => {
                        let change = change_of(field, FieldKind::Text.into(), String::new());
                        (Some(change), Cell::Text(typed.text.clone()))
                    }
                }
            }
        };
        let first = text.is_some() && alone;
        let turned = change.as_ref().map(|it| (it.kind, it.format.clone()));
        let formula = change.as_ref().is_some_and(|it| !it.formula.is_empty());
        let own = (!formula).then(|| RowChange::of(row.clone(), vec![(field.id.clone(), cell)]));
        let mut cells = match change.is_some() && !alone {
            true => self.said_in(table, field, region)?,
            false => Vec::new(),
        };
        cells.retain(|(other, given)| other != row && !given.text.is_empty());
        let mut rows: Vec<_> = cells
            .into_iter()
            .map(|(row, given)| {
                let given = as_shown(given);
                converted(&field.id, row, Cell::Text(given.text), given.outside)
            })
            .collect();
        rows.extend(own);
        let change = TableChange {
            rows,
            fields: change.into_iter().collect(),
            ..TableChange::of(table.clone())
        };
        let applied = match self.change_tables(actor, origin, vec![change]) {
            Err(Error::NoChange) => None,
            applied => Some(applied?),
        };
        Ok(Typed {
            turned,
            first,
            applied,
        })
    }

    pub(crate) fn change_tables(
        &mut self,
        actor: Actor,
        origin: Origin,
        tables: Vec<TableChange>,
    ) -> Result<Applied, Error> {
        self.apply(Request {
            actor,
            origin,
            mutation: Mutation::ChangeTables { tables },
        })
    }
}
