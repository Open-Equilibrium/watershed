use std::collections::{HashMap, HashSet};

use crate::found_field::read_as;
use crate::store::Store;
use crate::table_range::{OwnColumn, file_fits, writable};
use crate::typed_text::Order;
use crate::{
    BlockId, Cell, Error, Field, FieldId, FieldKind, FoundKind, Given, MAX_OPTIONS, NewOption,
    NumberStyle, OptionId, PasteMisfit, Permission, Region, RowId, RowNames, Workspace, database,
    values,
};

pub(crate) struct Column {
    pub(crate) table: usize,
    pub(crate) field: Field,
    pub(crate) added: bool,
    pub(crate) changed: bool,
    pub(crate) known: HashMap<String, Vec<(String, OptionId)>>,
    pub(crate) options: Vec<NewOption>,
    pub(crate) color: u8,
    pub(crate) as_text: Option<String>,
}

impl Column {
    pub(crate) fn of(table: usize, field: Field, added: bool) -> Self {
        let mut known: HashMap<String, Vec<(String, OptionId)>> = HashMap::new();
        for option in &field.options {
            let name = option.name.trim();
            let alike = known.entry(name.to_lowercase()).or_default();
            alike.push((name.to_owned(), option.id.clone()));
        }
        Self {
            table,
            known,
            color: field.options.last().map_or(0, |last| (last.color + 1) % 10),
            field,
            added,
            changed: false,
            options: Vec::new(),
            as_text: None,
        }
    }

    fn has_room(&self, names: &[String]) -> bool {
        let keys = names.iter().map(|name| name.to_lowercase());
        let fresh: HashSet<String> = keys.filter(|key| !self.known.contains_key(key)).collect();
        self.field.options.len() + self.options.len() + fresh.len() <= MAX_OPTIONS
    }

    fn named(&self, name: &str) -> Option<&OptionId> {
        let alike = self.known.get(&name.to_lowercase())?;
        let same = alike.iter().find(|(known, _)| known == name);
        same.or(alike.first()).map(|(_, option)| option)
    }

    fn option(&mut self, name: &str) -> Result<OptionId, Error> {
        if let Some(known) = self.named(name) {
            return Ok(known.clone());
        }
        let option = OptionId::new()?;
        self.options.push(NewOption {
            field: self.field.id.clone(),
            option: option.clone(),
            name: name.to_owned(),
            color: self.color,
        });
        self.color = (self.color + 1) % 10;
        let made = (name.to_owned(), option.clone());
        self.known
            .entry(name.to_lowercase())
            .or_default()
            .push(made);
        Ok(option)
    }

    pub(crate) fn select(&mut self, given: &Given, names_new: bool) -> Result<Fit, Error> {
        let Some(text) = given.filled() else {
            return Ok(Fit::Cell(Cell::Empty));
        };
        let several = self.field.several;
        let splits = several && given.own_number().is_none();
        let names = match splits && self.named(text).is_none() {
            true => values::split_names(text),
            false => vec![text.to_owned()],
        };
        if names.len() > values::MAX_VALUES {
            return Ok(Fit::Not(PasteMisfit::TooManyValues));
        }
        if !self.has_room(&names) {
            return Ok(Fit::Not(PasteMisfit::TooManyOptions));
        }
        if !names_new && names.iter().any(|name| self.named(name).is_none()) {
            return Ok(Fit::Not(PasteMisfit::FromOutside));
        }
        let mut held = Vec::with_capacity(names.len());
        for name in names {
            let option = self.option(&name)?;
            if !held.contains(&option) {
                held.push(option);
            }
        }
        let held: Vec<&str> = held.iter().map(OptionId::as_str).collect();
        Ok(Fit::Cell(values::holding(
            FieldKind::Select,
            several,
            &held,
        )))
    }
}

#[derive(Default)]
pub(crate) struct Names {
    pub(crate) table: String,
    pub(crate) title: Option<FieldId>,
    pub(crate) rows: HashMap<String, Vec<RowId>>,
    pub(crate) ids: HashMap<String, Vec<RowId>>,
}

impl Names {
    pub(crate) fn find(&self, name: &str) -> &[RowId] {
        let found = self.rows.get(name).or_else(|| self.ids.get(name));
        found.map_or(&[], Vec::as_slice)
    }
}

pub(crate) enum Fit {
    Cell(Cell),
    Rows(Vec<Linked>),
    Not(PasteMisfit),
}

#[derive(Clone)]
pub(crate) enum Linked {
    Row(RowId),
    Missing(String),
    Several(String),
}

#[derive(Clone, Copy)]
pub(crate) struct Orders {
    pub(crate) number: Order,
    pub(crate) day: Order,
    pub(crate) currencies: bool,
}

pub(crate) fn most_fitting(orders: [Order; 2], fits: impl Fn(Order) -> usize) -> Order {
    let [own, other] = orders;
    if fits(other) > fits(own) { other } else { own }
}

impl Orders {
    pub(crate) fn turned(self, region: &Region) -> Self {
        let other = |held: Order, [own, other]: [Order; 2]| if held == own { other } else { own };
        Self {
            number: other(self.number, region.number_orders()),
            day: other(self.day, region.day_orders()),
            ..self
        }
    }

    pub(crate) fn in_region(self, cells: &[&Given], region: &Region) -> Self {
        let [own, _] = region.number_orders();
        let read = |cell: &Given, order: Order| region.number(cell, order).map(|it| it.number);
        let misread = cells.iter().any(|cell| {
            let said = read(cell, own);
            said.is_some() && said != read(cell, self.number)
        });
        Self {
            number: if misread { own } else { self.number },
            ..self
        }
    }

    pub(crate) fn other_currency(&self, read: &NumberStyle, held: &NumberStyle) -> bool {
        match (read, held) {
            (NumberStyle::Currency(one), NumberStyle::Currency(other)) => one != other,
            (NumberStyle::Currency(_), _) => self.currencies,
            _ => false,
        }
    }

    pub(crate) fn shown(&self) -> (bool, char) {
        (self.day.day_first, self.number.decimal)
    }

    pub(crate) fn of(cells: &[&Given], region: &Region) -> Self {
        let foreign = cells.iter().filter(|cell| cell.own_number().is_none());
        let foreign: Vec<&&Given> = foreign.collect();
        let count =
            |read: &dyn Fn(&Given) -> bool| foreign.iter().filter(|cell| read(cell)).count();
        let currency = |cell: &&Given| {
            let mut read = region.number_orders().into_iter();
            let read = read.find_map(|order| Some(region.number(cell, order)?.style));
            match read {
                Some(NumberStyle::Currency(code)) => Some(code),
                _ => cell.currency.clone(),
            }
        };
        let mut currencies = cells.iter().filter_map(currency);
        let first = currencies.next();
        Self {
            currencies: currencies.any(|other| Some(other) != first),
            number: most_fitting(region.number_orders(), |order| {
                count(&|cell| region.number(cell, order).is_some())
            }),
            day: most_fitting(region.day_orders(), |order| {
                count(&|cell| region.day(cell, order, true).is_some())
            }),
        }
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn own_kind(&mut self, column: &OwnColumn) -> Result<Option<FoundKind>, Error> {
        let linked = match &column.link {
            Some(table) => self.table_name(table)?.is_some(),
            None => false,
        };
        let holds = match column.kind {
            FieldKind::Link => linked,
            FieldKind::Formula => return Ok(None),
            kind => writable(kind),
        };
        Ok(Some(match holds {
            true => FoundKind {
                kind: column.kind,
                several: column.several && values::holds_values(column.kind),
                format: column.format.clone(),
                table: column
                    .link
                    .clone()
                    .filter(|_| column.kind == FieldKind::Link),
                unsure: false,
            },
            false => FieldKind::Text.into(),
        }))
    }

    pub(crate) fn names_to_link(&mut self, table: &BlockId) -> Result<Vec<RowNames>, Error> {
        let named = self.linked_names(table)?;
        let once = named.rows.into_iter().filter(|(_, rows)| rows.len() == 1);
        Ok(vec![RowNames {
            table: table.clone(),
            names: once.map(|(name, _)| name).collect(),
        }])
    }

    pub(crate) fn linked_names(&mut self, table: &BlockId) -> Result<Names, Error> {
        let Some(database) = self.database(table)? else {
            return Ok(Names::default());
        };
        let title = database
            .title()
            .filter(|title| title.kind == FieldKind::Text);
        let mut names = Names {
            table: self.table_name(table)?.unwrap_or_default(),
            title: title.map(|title| title.id.clone()),
            ..Names::default()
        };
        let mut listed: Vec<_> = self
            .row_names(&Permission::Owner, table, None)?
            .into_iter()
            .collect();
        listed.sort_by(|(one, _), (other, _)| one.cmp(other));
        for (row, linked) in listed {
            let name = linked.name.trim();
            if !name.is_empty() {
                let known = names.rows.entry(name.to_owned()).or_default();
                known.push(row.clone());
            }
            if let Some(id) = linked.shown_id {
                names.ids.entry(id).or_default().push(row);
            }
        }
        Ok(names)
    }

    pub(crate) fn fit(
        &mut self,
        (column, links): (&mut Column, &HashMap<BlockId, Names>),
        given: &Given,
        orders: &Orders,
        region: &Region,
    ) -> Result<Fit, Error> {
        let field = &column.field;
        if let Some(kept) = self.own_fits(field, given, orders)? {
            return Ok(Fit::Cell(kept));
        }
        let Some(text) = given.filled() else {
            return Ok(Fit::Cell(Cell::Empty));
        };
        Ok(match field.kind {
            FieldKind::Text => Fit::Cell(Cell::Text(given.text.clone())),
            FieldKind::Number if given.own_number().is_some() => {
                Fit::Not(PasteMisfit::OtherCurrency)
            }
            FieldKind::Number | FieldKind::Date | FieldKind::Checkbox => {
                let read = read_as(given, (field.kind, &field.format), orders, region);
                read.map_or_else(
                    || {
                        Fit::Not(match field.kind {
                            FieldKind::Date => PasteMisfit::NoDate,
                            FieldKind::Checkbox => PasteMisfit::NoCheck,
                            _ if region.number(given, orders.number).is_some() => {
                                PasteMisfit::OtherCurrency
                            }
                            _ => PasteMisfit::NoNumber,
                        })
                    },
                    Fit::Cell,
                )
            }
            FieldKind::Select => return column.select(given, given.outside.is_none()),
            FieldKind::Link => {
                let Some(names) = field.link.as_ref().and_then(|table| links.get(table)) else {
                    return Ok(Fit::Not(PasteMisfit::NoTable));
                };
                let splits = field.several && given.own_number().is_none();
                let whole = !splits || !names.find(text).is_empty();
                let asked = match whole {
                    true => vec![text.to_owned()],
                    false => values::split_names(text),
                };
                if asked.len() > values::MAX_VALUES {
                    return Ok(Fit::Not(PasteMisfit::TooManyValues));
                }
                let found = asked.into_iter().map(|name| match names.find(&name) {
                    [] => Linked::Missing(name),
                    [row] => Linked::Row(row.clone()),
                    _ => Linked::Several(name),
                });
                Fit::Rows(found.collect())
            }
            FieldKind::File
            | FieldKind::Formula
            | FieldKind::Button
            | FieldKind::Agent
            | FieldKind::CreatedTime
            | FieldKind::CreatedBy
            | FieldKind::EditedTime
            | FieldKind::EditedBy
            | FieldKind::Id => Fit::Not(PasteMisfit::NoFile),
        })
    }

    pub(crate) fn own_fits(
        &mut self,
        field: &Field,
        given: &Given,
        orders: &Orders,
    ) -> Result<Option<Cell>, Error> {
        let Some(cell) = &given.own else {
            return Ok(None);
        };
        let known = |id: &OptionId| field.options.iter().any(|option| option.id == *id);
        let fits = match (field.kind, cell) {
            (FieldKind::Text, Cell::Text(_)) | (FieldKind::Checkbox, Cell::Checkbox(_)) => true,
            (FieldKind::Number, Cell::Number(number)) => {
                let own = given.currency.clone().map(NumberStyle::Currency);
                let other = own.is_some_and(|own| orders.other_currency(&own, &field.format.style));
                number.is_finite() && !other
            }
            (FieldKind::Date, Cell::Date(day)) => database::valid_date(day),
            (FieldKind::Select, Cell::Select(option)) => known(option),
            (FieldKind::Select, Cell::Options(options)) => {
                (field.several || options.len() == 1) && options.iter().all(known)
            }
            (FieldKind::File, Cell::Files(files)) => {
                let mut held = file_fits(field, cell);
                for file in files.iter().take(database::MAX_FILES) {
                    held = held && self.store.attachment_size(&file.attachment)?.is_some();
                }
                held
            }
            (FieldKind::Link, Cell::Links(rows)) => {
                let count = values::count(cell);
                let few = (field.several || count == 1) && count <= values::MAX_VALUES;
                match field.link.as_ref().filter(|_| few) {
                    Some(target) => {
                        let index = self.table_index(target)?.1;
                        rows.iter().all(|row| index.positions.contains_key(row))
                    }
                    None => false,
                }
            }
            _ => false,
        };
        let several = field.several;
        Ok(fits.then(|| match field.kind {
            FieldKind::Select => values::holding(field.kind, several, &values::ids(cell)),
            _ => cell.clone(),
        }))
    }
}
