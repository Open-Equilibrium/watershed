use crate::address_kind::AddressKind;
use crate::database::{self, convertible};
use crate::database_query::search_rows;
use crate::paste_fit::Orders;
use crate::store::Store;
use crate::table_paste::numbered_name;
use crate::table_range::{own_given, unique_name};
use crate::values::{MAX_VALUES, distinct, holding, holds_values, split_names};
use crate::{
    Actor, Applied, BlockId, Cell, Error, Field, FieldChange, FieldId, FieldKind, FoundKind, Given,
    MAX_OPTIONS, Mutation, NewOption, NumberFormat, NumberStyle, OptionId, Origin, Permission,
    Region, Request, RowChange, RowId, TableChange, Workspace, find_kind,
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

fn read_as(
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
            let fits = read.filter(|read| match &read.style {
                NumberStyle::Currency(_) => read.style == format.style,
                _ => true,
            });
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

struct Read {
    format: NumberFormat,
    options: Vec<NewOption>,
    cells: Vec<(RowId, Cell)>,
}

fn rows_of(field: &FieldId, cells: impl IntoIterator<Item = (RowId, Cell)>) -> Vec<RowChange> {
    let cells = cells.into_iter().map(|(row, cell)| RowChange {
        kept: true,
        ..RowChange::of(row, vec![(field.clone(), cell)])
    });
    cells.collect()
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
            cells,
        } = match convertible(kind) && field.kind != FieldKind::File && !same {
            true => self.read_found(table, field, (kind, several), region)?,
            false => Read {
                format: field.format.clone(),
                options: Vec::new(),
                cells: Vec::new(),
            },
        };
        let change = FieldChange {
            kind,
            several,
            added: false,
            found: false,
            field: field.id.clone(),
            name: field.name.clone(),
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
            rows: rows_of(&field.id, cells),
            ..TableChange::of(table.clone())
        }];
        self.change_tables(actor, origin, tables)
    }

    fn said_in(
        &mut self,
        table: &BlockId,
        field: &Field,
        region: &Region,
    ) -> Result<Vec<(RowId, Given)>, Error> {
        let (_, index) = self.table_index(table)?;
        let mut rows = search_rows(index, &[&field.id], None);
        if matches!(field.kind, FieldKind::Link | FieldKind::Formula) {
            self.fill_rows(&Permission::Owner, table, &mut rows)?;
        }
        let said = rows.into_iter().filter_map(|row| {
            let given = own_given(field, &row, region);
            (!given.text.is_empty()).then_some((row.id, given))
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
        let texts = said
            .iter()
            .map(|(_, given)| Given::text(given.text.clone()));
        let texts: Vec<Given> = texts.collect();
        let orders = Orders::of(&texts.iter().collect::<Vec<_>>(), region);
        let numbers = texts
            .iter()
            .filter(|it| region.number(it, orders.number).is_some());
        let found = find_kind(&numbers.cloned().collect::<Vec<_>>(), region, &[]);
        let format = match to == FieldKind::Number && found.kind == to {
            true if field.kind != FieldKind::Formula => found.format,
            _ => field.format.clone().fitting(to),
        };
        let cells = said.into_iter().zip(&texts).map(|((row, given), text)| {
            let own = given.own_number().filter(|_| to == FieldKind::Number);
            let read = own.map(Cell::Number);
            let read = read.or_else(|| read_as(text, (to, &format), &orders, region));
            (row, read.unwrap_or(Cell::Text(given.text)))
        });
        Ok(Read {
            cells: cells.collect(),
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
        let mut known = database::named_options(self.table_doc(table)?, table, &field.id)?;
        let mut options = Vec::new();
        let mut cells = Vec::with_capacity(said.len());
        for (row, given) in said {
            let names = match several {
                true => split_names(&given.text),
                false => vec![given.text],
            };
            if names.len() > MAX_VALUES {
                return Err(Error::TooMany);
            }
            let mut held = Vec::with_capacity(names.len());
            for name in names {
                if !known.contains_key(&name) {
                    if known.len() >= MAX_OPTIONS {
                        return Err(Error::TooMany);
                    }
                    let option = OptionId::new()?;
                    options.push(NewOption {
                        field: field.id.clone(),
                        option: option.clone(),
                        name: name.clone(),
                        color: (known.len() % 10) as u8,
                    });
                    known.insert(name.clone(), option.to_string());
                }
                let option = known[&name].as_str();
                held.push(option.to_owned());
            }
            let held = distinct(held.iter().map(String::as_str));
            cells.push((row, holding(FieldKind::Select, several, &held)));
        }
        Ok(Read {
            format: field.format.clone(),
            options,
            cells,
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
        cells.retain(|(other, _)| other != row);
        let kept = cells
            .into_iter()
            .map(|(row, given)| (row, Cell::Text(given.text)));
        let mut rows = rows_of(&field.id, kept);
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
