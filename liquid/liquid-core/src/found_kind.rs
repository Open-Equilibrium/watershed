use std::collections::{HashMap, HashSet};

use crate::address_kind::AddressKind;
use crate::typed_text::{Order, Tick, TypedNumber};
use crate::{BlockId, FieldKind, Given, NumberFormat, NumberStyle, Region, values};

const MAX_TEXTS: usize = 20;
const TIMES: usize = 3;
const SHORT: usize = 40;
const FEWEST: usize = 20;
const MISFITS: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct FoundKind {
    pub kind: FieldKind,
    pub several: bool,
    pub format: NumberFormat,
    pub table: Option<BlockId>,
    pub unsure: bool,
}

#[derive(Clone, Debug)]
pub struct RowNames {
    pub table: BlockId,
    pub names: HashSet<String>,
}

impl From<FieldKind> for FoundKind {
    fn from(kind: FieldKind) -> Self {
        Self {
            kind,
            several: false,
            format: NumberFormat::default(),
            table: None,
            unsure: false,
        }
    }
}

pub fn find_kind(cells: &[Given], region: &Region, tables: &[RowNames]) -> FoundKind {
    let filled: Vec<&Given> = cells
        .iter()
        .filter(|cell| cell.filled().is_some())
        .collect();
    if filled.is_empty() {
        return FieldKind::Text.into();
    }
    checkbox(&filled, region)
        .or_else(|| date(&filled, region))
        .or_else(|| number(&filled, region))
        .or_else(|| link(&filled, tables))
        .or_else(|| address(&filled))
        .or_else(|| select(&filled))
        .unwrap_or_else(|| FieldKind::Text.into())
}

pub(crate) fn find_most(cells: &[Given], region: &Region, tables: &[RowNames]) -> FoundKind {
    let found = find_kind(cells, region, tables);
    let filled = cells.iter().filter(|cell| cell.filled().is_some());
    let count = filled.clone().count();
    if found.kind != FieldKind::Text || count < FEWEST {
        return found;
    }
    let most = |fits: &dyn Fn(&Given) -> bool, kind: FieldKind| {
        let fitting: Vec<Given> = filled.clone().filter(|it| fits(it)).cloned().collect();
        if MISFITS * (count - fitting.len()) > count {
            return None;
        }
        Some(find_kind(&fitting, region, &[])).filter(|found| found.kind == kind)
    };
    let days = region.day_orders().into_iter();
    let numbers = region.number_orders().into_iter();
    let mut days = days.filter_map(|order| {
        let fits = |it: &Given| region.day(it, order, false).is_some();
        most(&fits, FieldKind::Date)
    });
    let mut numbers = numbers.filter_map(|order| {
        let fits = |it: &Given| region.number(it, order).is_some();
        most(&fits, FieldKind::Number)
    });
    days.next().or_else(|| numbers.next()).unwrap_or(found)
}

pub(crate) fn number_format(cells: &[Given], region: &Region) -> NumberFormat {
    let mut formats = region.number_orders().into_iter().filter_map(|order| {
        let numbers = cells.iter().filter_map(|cell| region.number(cell, order));
        let numbers = one_style(numbers.collect())?;
        (!numbers.is_empty()).then(|| format_of(&numbers))
    });
    formats.next().unwrap_or_default()
}

pub(crate) fn two_ways(cells: &[Given], kind: FieldKind, region: &Region) -> bool {
    let read = |cell: &Given| -> [Option<String>; 2] {
        match kind {
            FieldKind::Date => region
                .day_orders()
                .map(|order| region.day(cell, order, true)),
            FieldKind::Number => region.number_orders().map(|order| {
                let read = region.number(cell, order)?;
                Some(read.number.to_string())
            }),
            _ => [None, None],
        }
    };
    let mut differs = false;
    for cell in cells {
        match read(cell) {
            [None, None] => {}
            [Some(own), Some(other)] => differs |= own != other,
            _ => return false,
        }
    }
    differs
}

fn checkbox(filled: &[&Given], region: &Region) -> Option<FoundKind> {
    let ticks = filled.iter().map(|cell| region.tick(cell.filled()?));
    let ticks: Vec<Tick> = ticks.collect::<Option<_>>()?;
    let marks = ticks.iter().filter(|tick| **tick == Tick::Mark).count();
    (marks == 0 || marks == ticks.len()).then(|| FieldKind::Checkbox.into())
}

fn all<T>(filled: &[&Given], read: impl Fn(&Given) -> Option<T>) -> Option<Vec<T>> {
    filled.iter().map(|cell| read(cell)).collect()
}

fn date(filled: &[&Given], region: &Region) -> Option<FoundKind> {
    let read = |order: Order| all(filled, |cell| region.day(cell, order, false));
    let [own, other] = region.day_orders().map(read);
    let unsure = matches!((&own, &other), (Some(own), Some(other)) if own != other);
    own.or(other).map(|_| FoundKind {
        unsure,
        ..FieldKind::Date.into()
    })
}

fn number(filled: &[&Given], region: &Region) -> Option<FoundKind> {
    let read = |order: Order| all(filled, |cell| region.number(cell, order)).and_then(one_style);
    let [own, other] = region.number_orders().map(read);
    let unsure = matches!((&own, &other), (Some(own), Some(other))
        if own.iter().zip(other).any(|(own, other)| own.number != other.number));
    let numbers = own.or(other)?;
    Some(FoundKind {
        format: format_of(&numbers),
        unsure,
        ..FieldKind::Number.into()
    })
}

fn one_style(numbers: Vec<TypedNumber>) -> Option<Vec<TypedNumber>> {
    let one = numbers.iter().all(|read| read.style == numbers[0].style);
    one.then_some(numbers)
}

fn format_of(numbers: &[TypedNumber]) -> NumberFormat {
    let style = numbers[0].style.clone();
    let decimals = numbers[0].decimals;
    let even = numbers.iter().all(|read| read.decimals == decimals);
    let fixed = even && (decimals > 0 || matches!(style, NumberStyle::Currency(_)));
    NumberFormat {
        decimals: fixed.then_some(decimals.min(crate::database::MAX_DECIMALS)),
        thousands: !numbers.iter().any(|read| read.grouped == Some(false)),
        style,
    }
}

fn link(filled: &[&Given], tables: &[RowNames]) -> Option<FoundKind> {
    let named = tables.iter().find(|table| {
        let mut texts = filled.iter().filter_map(|cell| cell.filled());
        texts.all(|text| table.names.contains(text))
    })?;
    Some(FoundKind {
        table: Some(named.table.clone()),
        ..FieldKind::Link.into()
    })
}

fn address(filled: &[&Given]) -> Option<FoundKind> {
    let read = all(filled, |cell| AddressKind::guessed(&cell.text))?;
    let one = read.iter().all(|address| *address == read[0]);
    one.then(|| FoundKind {
        format: NumberFormat::of_address(read[0]),
        ..FieldKind::Text.into()
    })
}

fn select(filled: &[&Given]) -> Option<FoundKind> {
    let texts: Vec<&str> = filled.iter().filter_map(|cell| cell.filled()).collect();
    let whole = come_back(texts.iter().map(|text| (*text).to_owned()));
    let parts: Vec<Vec<String>> = texts.iter().map(|text| values::split_names(text)).collect();
    let split = parts.iter().any(|parts| parts.len() > 1);
    let parted = split
        .then(|| come_back(parts.into_iter().flatten()))
        .flatten();
    let several = match (whole, parted) {
        (Some(whole), Some(parts)) => parts < whole,
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (None, None) => return None,
    };
    Some(FoundKind {
        several,
        ..FieldKind::Select.into()
    })
}

fn come_back(texts: impl Iterator<Item = String>) -> Option<usize> {
    let mut times: HashMap<String, usize> = HashMap::new();
    let mut count = 0;
    for text in texts {
        if text.chars().count() > SHORT || text.contains(['\n', '\r']) {
            return None;
        }
        count += 1;
        *times.entry(text.to_lowercase()).or_default() += 1;
        if times.len() > MAX_TEXTS {
            return None;
        }
    }
    (count >= TIMES * times.len()).then_some(times.len())
}
