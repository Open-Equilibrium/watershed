use crate::chart_axis::{date_of, day_of};
use crate::database::valid_date;
use crate::database_query::matches;
use crate::moving_date::Today;
use crate::zone::{Moment, Zone};
use crate::{Cell, FieldId, Filter, Match};

pub fn values_that_stay(filters: &[Filter], week_begins: i64) -> Vec<(FieldId, Vec<Cell>)> {
    let day = Moment::now(Zone::here()).day();
    values_on(Today { day, week_begins }, filters)
}

pub(crate) fn values_on(today: Today, filters: &[Filter]) -> Vec<(FieldId, Vec<Cell>)> {
    let mut found: Vec<(FieldId, Vec<Cell>)> = Vec::new();
    for Filter { field, .. } in filters {
        if found.iter().any(|(known, _)| known == field) {
            continue;
        }
        let own = filters.iter().filter(|filter| filter.field == *field);
        let asked = own.map(|Filter { matches, .. }| matches.on(today).unwrap_or(matches.clone()));
        found.push((field.clone(), values(today, &asked.collect::<Vec<_>>())));
    }
    found.retain(|(_, values)| !values.is_empty());
    found
}

fn values(today: Today, asked: &[Match]) -> Vec<Cell> {
    let mut named = asked.iter().filter_map(|asked| match asked {
        Match::Is(Cell::Checkbox(false) | Cell::Empty) => None,
        Match::Is(value) => Some(value.clone()),
        _ => None,
    });
    if let Some(value) = named.next() {
        return vec![value];
    }
    let stays = |cell: &Cell| asked.iter().all(|asked| matches(Some(cell), asked));
    if let Some(day) = nearest(today.day, asked, &stays) {
        return vec![day];
    }
    let offered = asked.iter().flat_map(|asked| match asked {
        Match::Contains(part) => vec![Cell::Text(part.clone())],
        Match::AllOf(options) => vec![options.clone()],
        Match::AnyOf(Cell::Options(options)) => options.iter().cloned().map(Cell::Select).collect(),
        _ => Vec::new(),
    });
    offered.filter(stays).collect()
}

fn nearest(today: i64, asked: &[Match], stays: &impl Fn(&Cell) -> bool) -> Option<Cell> {
    let edges = asked.iter().flat_map(|asked| match asked {
        Match::Between(from, until) => vec![from, until],
        Match::Above(Cell::Date(day)) | Match::Below(Cell::Date(day)) => vec![day],
        _ => Vec::new(),
    });
    let edges: Vec<i64> = edges.map(|day| day_of(day)).collect();
    if edges.is_empty() {
        return None;
    }
    let near = asked.len() as i64;
    let around = edges.into_iter().chain([today]);
    let days = around.flat_map(|day| day - near..=day + near);
    let mut days: Vec<i64> = days.collect();
    days.sort_by_key(|day| ((day - today).abs(), -day));
    let mut days = days.into_iter().map(date_of);
    let mut fit = days.by_ref().filter(|day| valid_date(day)).map(Cell::Date);
    fit.find(stays)
}
