use crate::MAX_GRID_LINES;
use crate::length::{Calcs, number};
use serde_json::{Map, Value};
use std::collections::HashMap;
use taffy::prelude::*;
use taffy::{
    GridTemplateArea, GridTemplateAreas, GridTemplateRepetition, MaxTrackSizingFunction, MinMax,
    MinTrackSizingFunction, RepetitionCount, TrackSizingFunction,
};

pub type Template = (Vec<GridTemplateComponent<String>>, Vec<Vec<String>>);

fn fixed(calcs: &mut Calcs, value: &Value) -> Option<TrackSizingFunction> {
    calcs.extent(value, |handle| MinMax {
        min: MinTrackSizingFunction::calc(handle),
        max: MaxTrackSizingFunction::calc(handle),
    })
}

fn track(calcs: &mut Calcs, value: &Value) -> TrackSizingFunction {
    if let Some([min, max]) = value["minmax"].as_array().map(Vec::as_slice) {
        let min = sized(calcs, min).min;
        let max = sized(calcs, max).max;
        return MinMax { min, max };
    }
    sized(calcs, value)
}

fn sized(calcs: &mut Calcs, value: &Value) -> TrackSizingFunction {
    if let Some(share) = number(&value["fr"]) {
        return fr(share.max(0.0));
    }
    if let Some(limit) = value.get("fit") {
        let min = MinTrackSizingFunction::auto();
        let limit = calcs.extent(limit, LengthPercentage::calc);
        let max = limit.map_or(MaxTrackSizingFunction::auto(), |limit| {
            MaxTrackSizingFunction::fit_content(limit)
        });
        return MinMax { min, max };
    }
    match value.as_str() {
        Some("min-content") => min_content(),
        Some("max-content") => max_content(),
        Some(_) => auto(),
        None => fixed(calcs, value).unwrap_or(auto()),
    }
}

fn list(value: Option<&Value>) -> impl Iterator<Item = &Value> {
    let list = value.and_then(Value::as_array);
    list.into_iter().flatten().take(MAX_GRID_LINES)
}

pub fn tracks(calcs: &mut Calcs, value: Option<&Value>) -> Vec<TrackSizingFunction> {
    list(value).map(|value| track(calcs, value)).collect()
}

fn repetition(
    calcs: &mut Calcs,
    count: &Value,
    value: Option<&Value>,
    lines: Option<&Value>,
    left: &mut usize,
) -> GridTemplateComponent<String> {
    let mut tracks = tracks(calcs, value);
    tracks.truncate(*left);
    let most = *left / tracks.len().max(1);
    let count = match count.as_str() {
        Some("auto-fit") => RepetitionCount::AutoFit,
        Some(_) => RepetitionCount::AutoFill,
        None => RepetitionCount::Count(count.as_u64().unwrap_or(1).min(most as u64) as u16),
    };
    *left -= tracks.len()
        * match count {
            RepetitionCount::Count(count) => usize::from(count),
            _ => 1,
        };
    let names = |entry| {
        list(Some(entry))
            .filter_map(Value::as_str)
            .map(str::to_owned)
    };
    let mut line_names: Vec<Vec<String>> =
        list(lines).map(|entry| names(entry).collect()).collect();
    line_names.resize(tracks.len() + 1, Vec::new());
    GridTemplateComponent::Repeat(GridTemplateRepetition {
        count,
        tracks,
        line_names,
    })
}

pub fn template(calcs: &mut Calcs, value: Option<&Value>) -> Template {
    let (mut components, mut names) = (Vec::new(), vec![Vec::new()]);
    let mut left = MAX_GRID_LINES;
    for entry in list(value) {
        if let Some(name) = entry["line"].as_str() {
            names
                .last_mut()
                .into_iter()
                .for_each(|last| last.push(name.to_owned()));
            continue;
        }
        if left == 0 {
            break;
        }
        components.push(match entry.get("repeat") {
            Some(count) => {
                let (tracks, lines) = (entry.get("tracks"), entry.get("lines"));
                repetition(calcs, count, tracks, lines, &mut left)
            }
            None => {
                left -= 1;
                GridTemplateComponent::Single(track(calcs, entry))
            }
        });
        names.push(Vec::new());
    }
    (components, names)
}

pub fn placement(style: &Map<String, Value>, name: &str) -> GridPlacement<String> {
    let most = MAX_GRID_LINES as i64;
    match style.get(name) {
        Some(Value::Number(line)) => {
            let line = line.as_i64().unwrap_or(1).clamp(-most, most);
            GridPlacement::Line((line as i16).into())
        }
        Some(Value::String(line)) if line != "auto" => GridPlacement::NamedLine(line.clone(), 0),
        Some(Value::Object(held)) => {
            let whole = |name: &str| held.get(name).and_then(Value::as_i64);
            let span = whole("span").map(|span| span.clamp(1, most) as u16);
            let line = held.get("line").and_then(Value::as_str);
            let nth = whole("nth").unwrap_or(1).clamp(-most, most) as i16;
            match (line, span) {
                (Some(name), Some(span)) => GridPlacement::NamedSpan(name.to_owned(), span),
                (Some(name), None) => GridPlacement::NamedLine(name.to_owned(), nth),
                (None, span) => GridPlacement::Span(span.unwrap_or(1)),
            }
        }
        _ => GridPlacement::Auto,
    }
}

pub fn areas(value: Option<&Value>) -> Option<GridTemplateAreas<String>> {
    let mut areas: Vec<GridTemplateArea<String>> = Vec::new();
    let mut known: HashMap<&str, usize> = HashMap::new();
    let (mut row_count, mut column_count) = (0, 0);
    for (row, cells) in (1..).zip(list(Some(value?))) {
        row_count = row;
        for (column, name) in (1..).zip(list(Some(cells))) {
            column_count = column_count.max(column);
            let name = name.as_str()?;
            if name == "." {
                continue;
            }
            match known.get(name) {
                Some(at) => {
                    let area = &mut areas[*at];
                    area.row_end = area.row_end.max(row + 1);
                    area.column_end = area.column_end.max(column + 1);
                }
                None => {
                    known.insert(name, areas.len());
                    areas.push(GridTemplateArea {
                        name: name.to_owned(),
                        row_start: row,
                        row_end: row + 1,
                        column_start: column,
                        column_end: column + 1,
                    });
                }
            }
        }
    }
    Some(GridTemplateAreas {
        areas,
        row_count,
        column_count,
    })
}
