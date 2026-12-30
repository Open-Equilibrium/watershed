use crate::columns::{Column, WIDEST, capped, even, shared, spanned, widest};
use crate::flex::flows;
use crate::tree::Pass;
use serde_json::{Map, Value};
use taffy::prelude::*;
use taffy::tree::{
    Baselines, LayoutInput, LayoutOutput, OofCandidates, OofPositioningArea, RequestedAxis,
    RunMode, ScrollableOverflow, SizingMode,
};
use taffy::{
    Direction, LayoutPartialTree, MaybeResolve, Point, ResolveOrZero, compute_hidden_layout,
    compute_oof_layout,
};

const MAX_COLUMNS: usize = 1_000;

#[derive(Clone, Debug)]
pub enum Part {
    Table(Grid),
    Caption { low: bool },
    Section { body: bool },
    Row,
    Cell(Place),
}

#[derive(Clone, Debug, Default)]
pub struct Grid {
    even: bool,
    gap: [f32; 2],
    columns: Vec<Column>,
}

#[derive(Clone, Copy, Debug)]
pub struct Place {
    column: usize,
    columns: usize,
    rows: usize,
    align: Align,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Align {
    Top,
    Middle,
    Bottom,
    Baseline,
}

fn px(value: &Value) -> f32 {
    let px = value.as_f64().unwrap_or(0.0) as f32;
    if px.is_finite() {
        px.clamp(0.0, WIDEST)
    } else {
        0.0
    }
}

fn count(value: &Value) -> usize {
    let whole = value.as_u64().unwrap_or(1);
    usize::try_from(whole).unwrap_or(1).min(MAX_COLUMNS)
}

impl Part {
    pub fn read(style: &Map<String, Value>) -> Option<Self> {
        if let Some(table) = style.get("table") {
            let columns = table["columns"].as_array().into_iter().flatten();
            let columns = columns.take(MAX_COLUMNS).map(|column| Column {
                most: px(&column[0]),
                fixed: column[0].is_number(),
                share: column[1].is_number().then(|| px(&column[1])),
                ..Column::default()
            });
            return Some(Self::Table(Grid {
                even: table["fixed"] == true,
                gap: [px(&table["gap"][0]), px(&table["gap"][1])],
                columns: columns.collect(),
            }));
        }
        if let Some(caption) = style.get("caption") {
            return Some(Self::Caption {
                low: caption == "bottom",
            });
        }
        if let Some(cell) = style.get("cell") {
            return Some(Self::Cell(Place {
                column: cell[0].as_u64().map_or(0, |_| count(&cell[0])),
                columns: count(&cell[1]).max(1),
                rows: count(&cell[2]).max(1),
                align: match cell[3].as_str() {
                    Some("top") => Align::Top,
                    Some("middle") => Align::Middle,
                    Some("bottom") => Align::Bottom,
                    _ => Align::Baseline,
                },
            }));
        }
        if let Some(section) = style.get("section") {
            return Some(Self::Section {
                body: section == true,
            });
        }
        style.contains_key("row").then_some(Self::Row)
    }
}

struct Cell {
    id: NodeId,
    row: usize,
    place: Place,
    least: f32,
    most: f32,
    width: Option<f32>,
    share: Option<f32>,
    tall: f32,
    rise: f32,
    plain: f32,
    fixed: bool,
}

struct Row {
    id: NodeId,
    section: usize,
    body: bool,
    tall: f32,
    fixed: bool,
    rise: f32,
    top: f32,
}

struct Built {
    cells: Vec<Cell>,
    rows: Vec<Row>,
    sections: Vec<NodeId>,
    captions: Vec<(NodeId, bool)>,
    columns: Vec<Column>,
    tall: bool,
}

type Known = Size<Option<f32>>;

impl Pass<'_, '_, '_> {
    fn ask(
        &mut self,
        id: NodeId,
        known: Known,
        space: AvailableSpace,
        mode: (RunMode, SizingMode),
        tall: bool,
    ) -> LayoutOutput {
        let axis = match mode.0 {
            RunMode::ComputeSize => RequestedAxis::Horizontal,
            _ => RequestedAxis::Both,
        };
        let inputs = LayoutInput {
            parent_size: known,
            available_space: Size {
                width: space,
                height: AvailableSpace::MaxContent,
            },
            known_dimensions: known,
            known_dimensions_are_definite: Size {
                width: true,
                height: tall,
            },
            sizing_mode: mode.1,
            axis,
            run_mode: mode.0,
            vertical_margins_are_collapsible: Line::FALSE,
        };
        self.compute_child_layout(id, inputs)
    }

    fn outer(&self, id: NodeId, length: Dimension, basis: Option<f32>, edges: f32) -> Option<f32> {
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let px = length.maybe_resolve(basis, calc)?;
        Some(match self.node(id).style.box_sizing {
            BoxSizing::BorderBox => px.max(edges),
            BoxSizing::ContentBox => px + edges,
        })
    }

    fn cell(&mut self, id: NodeId, row: usize, place: Place) -> Cell {
        let wide = |pass: &mut Self, space| {
            let mode = (RunMode::ComputeSize, SizingMode::ContentSize);
            pass.ask(id, Size::NONE, space, mode, true).size.width
        };
        let least = wide(self, AvailableSpace::MinContent);
        let most = wide(self, AvailableSpace::MaxContent);
        let (border, padding) = self.edges(id, None);
        let edges = (border + padding).horizontal_axis_sum();
        let length = self.node(id).style.size.width;
        let width = self.outer(id, length, None, edges);
        let share = match width {
            Some(_) => None,
            None => self.tree.share(length),
        };
        let floor = self
            .node(id)
            .style
            .min_size
            .width
            .maybe_resolve(None, |_, _| 0.0);
        let least = least.max(floor.unwrap_or(0.0));
        Cell {
            id,
            row,
            place,
            least,
            most: width.unwrap_or(most).max(least),
            width,
            share,
            tall: 0.0,
            rise: 0.0,
            plain: 0.0,
            fixed: false,
        }
    }

    fn shown(&mut self, id: NodeId) -> Vec<NodeId> {
        let children = self.node(id).children.iter().copied();
        let mut children: Vec<NodeId> = children.map(NodeId::from).collect();
        children.retain(|child| {
            let shown = self.node(*child).style.display != Display::None;
            if !shown {
                compute_hidden_layout(self, *child);
            }
            shown
        });
        children
    }

    fn built(&mut self, id: NodeId, grid: &Grid) -> Built {
        let mut built = Built {
            cells: Vec::new(),
            rows: Vec::new(),
            sections: Vec::new(),
            captions: Vec::new(),
            columns: grid.columns.clone(),
            tall: false,
        };
        for child in self.shown(id) {
            if let Some(Part::Caption { low }) = self.node(child).part {
                built.captions.push((child, low));
                continue;
            }
            let body = matches!(self.node(child).part, Some(Part::Section { body: true }));
            for row in self.shown(child) {
                for cell in self.shown(row) {
                    if let Some(Part::Cell(place)) = self.node(cell).part {
                        let cell = self.cell(cell, built.rows.len(), place);
                        built.cells.push(cell);
                    }
                }
                let fixed = self.outer(row, self.node(row).style.size.height, None, 0.0);
                built.rows.push(Row {
                    id: row,
                    section: built.sections.len(),
                    body,
                    tall: fixed.unwrap_or(0.0),
                    fixed: fixed.is_some(),
                    rise: 0.0,
                    top: 0.0,
                });
            }
            built.sections.push(child);
        }
        let ends = built.cells.iter();
        let ends = ends.map(|cell| cell.place.column + cell.place.columns);
        let wanted = ends.max().unwrap_or(0).min(MAX_COLUMNS);
        let many = built.columns.len().max(wanted);
        built.columns.resize(many, Column::default());
        let sections: Vec<usize> = built.rows.iter().map(|row| row.section).collect();
        for cell in &mut built.cells {
            let group = sections[cell.row..].iter();
            let left = group.take_while(|section| **section == sections[cell.row]);
            cell.place.column = cell.place.column.min(many.saturating_sub(1));
            cell.place.columns = cell.place.columns.min(many - cell.place.column);
            cell.place.rows = cell.place.rows.min(left.count());
        }
        built
    }

    fn columned(&mut self, built: &mut Built, grid: &Grid, even: bool) {
        let mut wide: Vec<usize> = Vec::new();
        for (index, cell) in built.cells.iter().enumerate() {
            let place = cell.place;
            if even {
                if cell.row > 0 {
                    continue;
                }
                let gaps = grid.gap[0] * (place.columns - 1) as f32;
                let each = 1.0 / place.columns as f32;
                for column in &mut built.columns[place.column..place.column + place.columns] {
                    if column.fixed || column.share.is_some() {
                        continue;
                    }
                    column.share = cell.share.map(|share| share * each);
                    if let Some(width) = cell.width {
                        column.fixed = true;
                        column.most = ((width - gaps) * each).max(0.0);
                    }
                }
                continue;
            }
            if place.columns > 1 {
                wide.push(index);
                continue;
            }
            let column = &mut built.columns[place.column];
            column.needs(cell.least, cell.most);
            column.fixed |= cell.width.is_some();
            if let Some(share) = cell.share {
                column.share = Some(column.share.unwrap_or(0.0).max(share));
            }
        }
        wide.sort_by_key(|index| {
            let place = built.cells[*index].place;
            (place.columns, place.column)
        });
        for index in wide {
            let cell = &built.cells[index];
            let place = cell.place;
            let gaps = grid.gap[0] * (place.columns - 1) as f32;
            spanned(
                &mut built.columns[place.column..place.column + place.columns],
                (cell.least - gaps).max(0.0),
                (cell.most - gaps).max(0.0),
                cell.share,
            );
        }
        capped(&mut built.columns);
        if even {
            for column in &mut built.columns {
                column.least = if column.fixed { column.most } else { 0.0 };
            }
        }
    }

    fn heights(&mut self, built: &mut Built, widths: &[f32], gap: [f32; 2]) {
        let mode = (RunMode::PerformLayout, SizingMode::ContentSize);
        for cell in &mut built.cells {
            let place = cell.place;
            let gaps = gap[0] * (place.columns - 1) as f32;
            let width: f32 = widths[place.column..place.column + place.columns]
                .iter()
                .sum();
            let known = Size {
                width: Some(width + gaps),
                height: None,
            };
            let space = AvailableSpace::Definite(width + gaps);
            let output = self.ask(cell.id, known, space, mode, true);
            let (border, padding) = self.edges(cell.id, known.width);
            let length = self.node(cell.id).style.size.height;
            let edges = (border + padding).vertical_axis_sum();
            let fixed = self.outer(cell.id, length, None, edges);
            cell.fixed = fixed.is_some();
            cell.plain = output.size.height;
            cell.tall = output.size.height.max(fixed.unwrap_or(0.0));
            let floor = output.size.height - border.bottom - padding.bottom;
            cell.rise = output.baselines.first.unwrap_or(floor);
            let row = &mut built.rows[cell.row];
            row.fixed |= fixed.is_some() && place.rows == 1;
            if place.align == Align::Baseline {
                row.rise = row.rise.max(cell.rise);
            }
        }
        for cell in &mut built.cells {
            if cell.place.align == Align::Baseline {
                let down = built.rows[cell.row].rise - cell.rise;
                cell.tall = cell.tall.max(cell.plain + down);
            }
        }
        for cell in built.cells.iter().filter(|cell| cell.place.rows == 1) {
            let row = &mut built.rows[cell.row];
            row.tall = row.tall.max(cell.tall);
        }
        let mut high: Vec<&Cell> = built.cells.iter().collect();
        high.retain(|cell| cell.place.rows > 1);
        high.sort_by_key(|cell| cell.place.rows);
        for cell in high {
            let rows = &mut built.rows[cell.row..cell.row + cell.place.rows];
            let held: f32 = rows.iter().map(|row| row.tall).sum();
            let extra = cell.tall - held - gap[1] * (cell.place.rows - 1) as f32;
            stretch(rows, extra, held, |_| true);
        }
    }

    fn captions(
        &mut self,
        built: &Built,
        width: f32,
        low: bool,
        from: f32,
        mut loose: Option<&mut OofCandidates>,
    ) -> f32 {
        let mut top = from;
        for (id, _) in built.captions.iter().filter(|(_, at)| *at == low) {
            let calc = |handle, basis| self.tree.resolve(handle, basis);
            let margin = self
                .node(*id)
                .style
                .margin
                .resolve_or_zero(Some(width), calc);
            let wide = (width - margin.horizontal_axis_sum()).max(0.0);
            let known = Size {
                width: Some(wide),
                height: None,
            };
            let mode = (RunMode::PerformLayout, SizingMode::InherentSize);
            let mut output = self.ask(*id, known, AvailableSpace::Definite(wide), mode, true);
            if let Some(loose) = loose.as_deref_mut() {
                let at = Point {
                    x: margin.left,
                    y: top + margin.top,
                };
                self.put(*id, at, &output, Some(width));
                output.oof_candidates.translate(at);
                loose.append(&mut output.oof_candidates);
            }
            top += output.size.height + margin.vertical_axis_sum();
        }
        top - from
    }

    fn put(&mut self, id: NodeId, location: Point<f32>, output: &LayoutOutput, basis: Option<f32>) {
        let (border, padding) = self.edges(id, basis);
        self.node_mut(id).layout = Layout {
            location,
            size: output.size,
            scrollable_overflow_rect: output.scrollable_overflow_rect,
            border,
            padding,
            ..Layout::with_order(0)
        };
    }

    fn filled(&self, id: NodeId, size: Size<f32>) -> f32 {
        let (border, padding) = self.edges(id, Some(size.width));
        let inside = self.node(id).children.iter();
        let inside = inside.map(|child| self.node((*child).into()));
        let inside = inside.filter(|child| flows(&child.style));
        let ends = inside.map(|child| {
            let laid = &child.layout;
            laid.location.y + laid.size.height + laid.margin.bottom
        });
        ends.fold(border.top + padding.top, f32::max) + padding.bottom + border.bottom
    }

    fn cells(&mut self, built: &Built, widths: &[f32], gap: [f32; 2]) -> Vec<OofCandidates> {
        let mut starts = vec![0.0];
        for width in widths {
            starts.push(starts[starts.len() - 1] + width + gap[0]);
        }
        let mut loose: Vec<OofCandidates> = Vec::new();
        loose.resize_with(built.rows.len(), OofCandidates::new);
        for cell in &built.cells {
            let place = cell.place;
            let rows = &built.rows[cell.row..cell.row + place.rows];
            let last = &rows[rows.len() - 1];
            let size = Size {
                width: starts[place.column + place.columns] - starts[place.column] - gap[0],
                height: last.top + last.tall - rows[0].top,
            };
            let known = size.map(Some);
            let mode = (RunMode::PerformLayout, SizingMode::InherentSize);
            let space = AvailableSpace::Definite(size.width);
            let tall = built.tall || cell.fixed;
            let mut plain = cell.plain;
            if tall {
                self.ask(cell.id, known, space, mode, true);
                plain = self.filled(cell.id, size);
            }
            let down = match place.align {
                Align::Top => 0.0,
                Align::Middle => (size.height - plain) / 2.0,
                Align::Bottom => size.height - plain,
                Align::Baseline => rows[0].rise - cell.rise,
            };
            let (_, padding) = self.edges(cell.id, Some(size.width));
            let node = self.node_mut(cell.id);
            let style = node.style.clone();
            node.style.padding.top = LengthPercentage::length(padding.top + down.max(0.0));
            node.forget();
            let mut output = self.ask(cell.id, known, space, mode, tall);
            output.size = size;
            let at = Point {
                x: starts[place.column],
                y: 0.0,
            };
            self.put(cell.id, at, &output, Some(size.width));
            let node = self.node_mut(cell.id);
            node.style = style;
            node.forget();
            output.oof_candidates.translate(at);
            loose[cell.row].append(&mut output.oof_candidates);
        }
        loose
    }

    fn settled(
        &mut self,
        built: &Built,
        from: Point<f32>,
        widths: &[f32],
        gap: [f32; 2],
    ) -> OofCandidates {
        let across = widths.iter().sum::<f32>() + gap[0] * widths.len().saturating_sub(1) as f32;
        let mut loose = self.cells(built, widths, gap);
        let mut all = OofCandidates::new();
        let mut top = from.y;
        let mut next = 0;
        for (index, section) in built.sections.iter().enumerate() {
            let start = next;
            let rows = built.rows[start..].iter();
            let rows = rows.take_while(|row| row.section == index);
            next += rows.count();
            let rows = &built.rows[start..next];
            if let Some(first) = rows.first() {
                top = from.y + first.top;
            }
            let mut held = OofCandidates::new();
            let mut bottom = top;
            for (at, row) in (start..).zip(rows) {
                let mut output = flat(across, row.tall);
                output.oof_candidates = loose[at].take();
                compute_oof_layout(self, row.id, &mut output);
                let place = Point {
                    x: 0.0,
                    y: from.y + row.top - top,
                };
                self.put(row.id, place, &output, None);
                output.oof_candidates.translate(place);
                held.append(&mut output.oof_candidates);
                bottom = from.y + row.top + row.tall;
            }
            let mut output = flat(across, bottom - top);
            output.oof_candidates = held;
            compute_oof_layout(self, *section, &mut output);
            let place = Point { x: from.x, y: top };
            self.put(*section, place, &output, None);
            output.oof_candidates.translate(place);
            all.append(&mut output.oof_candidates);
            top = bottom;
        }
        all
    }

    fn table_width(&self, id: NodeId, inputs: &LayoutInput, least: f32, most: f32) -> f32 {
        let parent = inputs.parent_size.width;
        let (border, padding) = self.edges(id, parent);
        let edges = (border + padding).horizontal_axis_sum();
        let style = &self.node(id).style;
        let styled = inputs.sizing_mode == SizingMode::InherentSize;
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let limit = |length: LengthPercentageAuto| {
            let px = length.maybe_resolve(parent, calc).filter(|_| styled);
            px.map(|px| match style.box_sizing {
                BoxSizing::BorderBox => px,
                BoxSizing::ContentBox => px + edges,
            })
        };
        let sized = self.outer(id, style.size.width, parent, edges);
        let wide = match (inputs.known_dimensions.width, sized.filter(|_| styled)) {
            (Some(known), _) => return known.max(least),
            (_, Some(sized)) => sized,
            _ => match inputs.available_space.width {
                AvailableSpace::MinContent => least,
                AvailableSpace::MaxContent => most,
                AvailableSpace::Definite(room) => most.min(room),
            },
        };
        let wide = wide.min(limit(style.max_size.width).unwrap_or(f32::INFINITY));
        wide.max(limit(style.min_size.width).unwrap_or(0.0))
            .max(least)
    }

    pub fn tabled(&mut self, id: NodeId, inputs: LayoutInput, grid: &Grid) -> LayoutOutput {
        let parent = inputs.parent_size.width;
        let (border, padding) = self.edges(id, parent);
        let edges = border + padding;
        let mut built = self.built(id, grid);
        let length = self.node(id).style.size.width;
        let evenly = grid.even && self.outer(id, length, parent.or(Some(0.0)), 0.0).is_some();
        self.columned(&mut built, grid, evenly);
        let many = built.columns.len();
        let gap = if many == 0 { [0.0; 2] } else { grid.gap };
        let gaps = gap[0] * (many + 1) as f32 + edges.horizontal_axis_sum();
        let mut least = gaps + built.columns.iter().map(|column| column.least).sum::<f32>();
        let mode = (RunMode::ComputeSize, SizingMode::InherentSize);
        for (caption, _) in &built.captions {
            let narrow = self.ask(*caption, Size::NONE, AvailableSpace::MinContent, mode, true);
            least = least.max(narrow.size.width);
        }
        let most = least.max(gaps + widest(&built.columns));
        let width = self.table_width(id, &inputs, least, most);
        if inputs.run_mode == RunMode::ComputeSize && inputs.axis == RequestedAxis::Horizontal {
            return flat(width, inputs.known_dimensions.height.unwrap_or(0.0));
        }
        let room = (width - gaps).max(0.0);
        let divide = if evenly { even } else { shared };
        let widths = match self.node(id).style.direction {
            Direction::Ltr => divide(&built.columns, room),
            Direction::Rtl => {
                let columns: Vec<Column> = built.columns.iter().rev().copied().collect();
                divide(&columns, room).into_iter().rev().collect()
            }
        };
        self.heights(&mut built, &widths, gap);
        let head = self.captions(&built, width, false, 0.0, None);
        let foot = self.captions(&built, width, true, 0.0, None);
        let many = built.rows.len();
        let around = edges.vertical_axis_sum()
            + if many == 0 {
                0.0
            } else {
                gap[1] * (many + 1) as f32
            };
        let held: f32 = built.rows.iter().map(|row| row.tall).sum();
        let length = self.node(id).style.size.height;
        let styled = self.outer(
            id,
            length,
            inputs.parent_size.height,
            edges.vertical_axis_sum(),
        );
        let wanted = match inputs.known_dimensions.height {
            Some(known) => known - head - foot,
            None => styled.unwrap_or(0.0),
        };
        built.tall = wanted > 0.0;
        let extra = wanted - around - held;
        let body = built.rows.iter().any(|row| row.body);
        let mut rows = built.rows.iter().filter(|row| !body || row.body);
        let open = rows.any(|row| !row.fixed && row.tall > 0.0);
        let grows = |row: &Row| (!body || row.body) && (!open || !row.fixed);
        let rest = built.rows.iter().filter(|row| grows(row));
        let rest = rest.map(|row| row.tall).sum();
        stretch(&mut built.rows, extra, rest, grows);
        let mut top = 0.0;
        for row in &mut built.rows {
            row.top = top;
            top += row.tall + gap[1];
        }
        let tall =
            (top + if many == 0 { 0.0 } else { gap[1] } + edges.vertical_axis_sum()).max(wanted);
        let from = Point {
            x: edges.left + gap[0],
            y: head + edges.top + gap[1],
        };
        let mut output = flat(width, head + tall + foot);
        let first = built.rows.first().map(|row| match row.rise > 0.0 {
            true => from.y + row.rise,
            false => from.y + row.tall,
        });
        output.baselines = Baselines::from_first(first);
        output.oof_positioning_area = Some(OofPositioningArea {
            size: output.size - border.sum_axes(),
            offset: Point {
                x: border.left,
                y: border.top,
            },
        });
        self.node_mut(id).inset = [head, foot];
        if inputs.run_mode == RunMode::PerformLayout {
            let mut loose = self.settled(&built, from, &widths, gap);
            self.captions(&built, width, false, 0.0, Some(&mut loose));
            self.captions(&built, width, true, head + tall, Some(&mut loose));
            output.oof_candidates = loose;
        }
        output
    }
}

fn flat(width: f32, height: f32) -> LayoutOutput {
    let size = Size { width, height };
    let whole = Rect {
        left: 0.0,
        right: width,
        top: 0.0,
        bottom: height,
    };
    let reversed = Point { x: false, y: false };
    let mut output = LayoutOutput::from_sizes(size, ScrollableOverflow::new(whole, reversed));
    output.oof_positioning_area = Some(OofPositioningArea {
        size,
        offset: Point::ZERO,
    });
    output
}

fn stretch(rows: &mut [Row], extra: f32, held: f32, wanted: impl Fn(&Row) -> bool) {
    if extra <= 0.0 {
        return;
    }
    if held <= 0.0 {
        if let Some(last) = rows.last_mut() {
            last.tall += extra;
        }
        return;
    }
    for row in rows.iter_mut().filter(|row| wanted(row)) {
        row.tall += extra * row.tall / held;
    }
}
