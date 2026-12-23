use crate::paste_fit::{Orders, other_currency};
use crate::store::Store;
use crate::table_paste::numbered_name;
use crate::table_range::unique_name;
use crate::{
    Actor, Applied, BlockId, Cell, Error, Field, FieldChange, FieldId, FieldKind, FoundKind, Given,
    Mutation, NumberFormat, Origin, Region, Request, RowChange, RowId, TableChange, Workspace,
    find_kind,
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

fn read_as(given: &Given, found: &FoundKind, region: &Region) -> Option<Cell> {
    let orders = Orders::of(&[given], region);
    match found.kind {
        FieldKind::Text => Some(Cell::Text(given.text.clone())),
        FieldKind::Number => region
            .number(given, orders.number)
            .filter(|read| !other_currency(&read.style, &found.format.style))
            .map(|read| Cell::Number(read.number)),
        FieldKind::Date => region.day(given, orders.day, true).map(Cell::Date),
        FieldKind::Checkbox => {
            let tick = given.filled().and_then(|text| region.tick(text));
            tick.map(|tick| Cell::Checkbox(tick.ticked()))
        }
        _ => None,
    }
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
        kind: FieldKind,
    ) -> Result<Applied, Error> {
        let database = self.database(table)?.ok_or(Error::NotFound)?;
        let field = database.field(field)?;
        if !field.found {
            return Err(Error::WrongKind);
        }
        let format = field.format.clone();
        let mut change = change_of(
            field,
            FoundKind {
                format,
                ..kind.into()
            },
            String::new(),
        );
        change.found = false;
        let change = TableChange {
            fields: vec![change],
            ..TableChange::of(table.clone())
        };
        self.change_tables(actor, origin, vec![change])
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
        if !field.found {
            return Err(Error::WrongKind);
        }
        let (_, index) = self.table_index(table)?;
        let known = index.positions.get(row).ok_or(Error::NotFound)?;
        let others: Vec<(RowId, Cell)> = index
            .rows
            .iter()
            .enumerate()
            .filter(|(at, _)| at != known)
            .filter_map(|(_, other)| {
                let cell = other.cells.get(field.id.as_str())?;
                (*cell != Cell::Empty).then(|| (other.id.clone(), cell.clone()))
            })
            .collect();
        let given = Given::text(typed.text.clone());
        let text = given.filled();
        let (change, cell) = match (text, typed.text.trim_start().strip_prefix('=')) {
            (None, _) => (None, Cell::Empty),
            (Some(_), Some(formula)) if others.is_empty() => {
                let formula = formula.trim().to_owned();
                let change = change_of(field, FieldKind::Formula.into(), formula);
                (Some(change), Cell::Empty)
            }
            (Some(_), _) if others.is_empty() => {
                let found = find_kind(std::slice::from_ref(&given), region, &[]);
                let cell = read_as(&given, &found, region);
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
                match read_as(&given, &held, region) {
                    Some(cell) => (None, cell),
                    None => {
                        let change = change_of(field, FieldKind::Text.into(), String::new());
                        (Some(change), Cell::Text(typed.text.clone()))
                    }
                }
            }
        };
        let first = text.is_some() && others.is_empty();
        let turned = change.as_ref().map(|it| (it.kind, it.format.clone()));
        let to_text = change.as_ref().is_some_and(|it| it.kind == FieldKind::Text);
        let kept = others.into_iter().filter_map(|(row, cell)| match cell {
            Cell::Number(number) if to_text => {
                let text = region.written(number, &field.format);
                Some((row, Cell::Text(text)))
            }
            _ => None,
        });
        let formula = change.as_ref().is_some_and(|it| !it.formula.is_empty());
        let own = (!formula).then(|| (row.clone(), cell));
        let rows = kept.chain(own).map(|(row, cell)| RowChange {
            row,
            added: false,
            cells: vec![(field.id.clone(), cell)],
        });
        let change = TableChange {
            rows: rows.collect(),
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
