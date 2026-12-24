use crate::MAX_LAYOUT_STEPS;
use crate::tree::{LayoutTree, Node, Pass};
use serde_json::{Map, Value};
use std::collections::HashMap;
use taffy::prelude::*;
use taffy::tree::{LayoutInput, LayoutOutput, RequestedAxis, RunMode};
use taffy::{
    DetailedGridInfo, DetailedGridTracksInfo, DetailedLayoutInfo, Direction, LengthPercentageAuto,
    MaybeResolve, ResolveOrZero, compute_grid_layout,
};

pub(crate) const ACROSS: usize = 0;
pub(crate) const DOWN: usize = 1;
pub(crate) const MAX_SHARED_DEPTH: usize = 16;

type Lines = [(usize, usize); 2];

type Tracks = (
    Size<LengthPercentage>,
    [Vec<GridTemplateComponent<String>>; 2],
);

pub(crate) struct Shares {
    axes: [bool; 2],
    follows: [bool; 2],
    original: Style,
    settled: bool,
    cached: Option<Tracks>,
}

impl Shares {
    pub(crate) fn read(given: &Map<String, Value>, style: &Style) -> Option<Box<Self>> {
        let text = |name: &str| given.get(name).and_then(Value::as_str);
        let axes = ["grid-template-columns", "grid-template-rows"]
            .map(|name| text(name) == Some("subgrid"));
        let follows =
            ["column-gap", "row-gap"].map(|name| given.get(name).is_none_or(|gap| gap == "normal"));
        let grid = style.display == Display::Grid;
        (grid && axes.contains(&true)).then(|| {
            Box::new(Self {
                axes,
                follows,
                original: style.clone(),
                settled: false,
                cached: None,
            })
        })
    }
}

#[derive(Default)]
pub(crate) struct Probe {
    placing: bool,
    pub(crate) info: Option<DetailedGridInfo<String>>,
    pub(crate) places: HashMap<usize, Layout>,
    pub(crate) known: Vec<(usize, Size<Option<f32>>)>,
}

impl Probe {
    pub(crate) fn asks(&self, mut inputs: LayoutInput) -> Option<LayoutInput> {
        if inputs.run_mode == RunMode::PerformLayout {
            inputs.run_mode = RunMode::ComputeSize;
            inputs.axis = RequestedAxis::Both;
        }
        (!self.placing).then_some(inputs)
    }
}

pub(crate) struct Found {
    output: LayoutOutput,
    pub(crate) info: DetailedGridInfo<String>,
    places: HashMap<usize, Layout>,
}

#[derive(Clone)]
struct Item {
    node: usize,
    lines: Lines,
    extra: Option<(usize, [f32; 2])>,
    width: Option<Layout>,
    empty: bool,
}

#[derive(Clone, Copy)]
struct Count {
    before: usize,
    explicit: usize,
}

const FIXED: Count = Count {
    before: 0,
    explicit: 0,
};

impl Count {
    fn of(tracks: &DetailedGridTracksInfo<String>) -> Self {
        Self {
            before: tracks.negative_implicit_tracks.into(),
            explicit: tracks.explicit_tracks.into(),
        }
    }

    fn line(self, at: usize) -> GridPlacement<String> {
        let line = match at.checked_sub(self.before) {
            Some(after) => after as i16 + 1,
            None => -((self.explicit + 1 + self.before - at) as i16),
        };
        GridPlacement::Line(line.into())
    }

    fn lines(self, (start, end): (usize, usize)) -> Line<GridPlacement<String>> {
        Line {
            start: self.line(start),
            end: self.line(end),
        }
    }
}

struct Across {
    output: LayoutOutput,
    columns: DetailedGridTracksInfo<String>,
    places: HashMap<usize, Layout>,
}

fn tracks<T>(info: &DetailedGridInfo<T>, axis: usize) -> &DetailedGridTracksInfo<T>
where
    T: taffy::CheapCloneStr,
{
    match axis {
        ACROSS => &info.columns,
        _ => &info.rows,
    }
}

fn sizes(widths: &[f32]) -> Vec<GridTemplateComponent<String>> {
    let track = |width: &f32| GridTemplateComponent::Single(length(*width));
    widths.iter().map(track).collect()
}

pub(crate) fn widths(tracks: &DetailedGridTracksInfo<String>) -> Vec<f32> {
    let width = |track: &Line<f32>| (track.end - track.start).max(0.0);
    tracks.positions.iter().map(width).collect()
}

fn between(one: &Line<f32>, next: &Line<f32>) -> f32 {
    (next.start - one.end).max(one.start - next.end)
}

fn part(style: &mut Style, axis: usize, template: Vec<GridTemplateComponent<String>>) {
    match axis {
        ACROSS => style.grid_template_columns = template,
        _ => style.grid_template_rows = template,
    }
}

fn free(style: &mut Style, axis: usize) {
    let (size, limit) = (Dimension::auto(), LengthPercentageAuto::auto());
    match axis {
        ACROSS => {
            style.size.width = size;
            (style.min_size.width, style.max_size.width) = (limit, limit);
            style.justify_self = Some(AlignItems::STRETCH);
        }
        _ => {
            style.size.height = size;
            (style.min_size.height, style.max_size.height) = (limit, limit);
            style.align_self = Some(AlignItems::STRETCH);
        }
    }
    style.aspect_ratio = None;
}

fn within(line: &mut Line<GridPlacement<String>>, count: usize) {
    let most = count as i16;
    for side in [&mut line.start, &mut line.end] {
        *side = match &*side {
            GridPlacement::Span(span) => GridPlacement::Span((*span).min(count as u16)),
            GridPlacement::Line(at) => {
                GridPlacement::Line(at.as_i16().clamp(-most - 1, most + 1).into())
            }
            other => other.clone(),
        };
    }
}

impl Pass<'_, '_, '_> {
    fn flowing(&self, id: NodeId) -> bool {
        let style = self.node(id).seen(|seen| &seen.grid);
        style.display != Display::None
            && !matches!(style.position, Position::Absolute | Position::Fixed)
    }

    fn follows(&self, id: NodeId) -> [bool; 2] {
        let node = self.node(id);
        let led = node
            .parent
            .is_some_and(|parent| self.tree.nodes[parent].style.display == Display::Grid);
        match &node.shares {
            Some(shares) if led && self.flowing(id) => shares.axes,
            _ => [false; 2],
        }
    }

    fn kids(&self, id: NodeId) -> Vec<usize> {
        let children = self.node(id).children.iter().copied();
        children.filter(|kid| self.flowing((*kid).into())).collect()
    }

    fn leads(&self, id: NodeId) -> bool {
        let mut children = self.node(id).children.iter();
        children.any(|child| {
            let node = &self.tree.nodes[*child];
            node.shares.is_some() && self.follows((*child).into()).contains(&true)
        })
    }

    fn shared_depth(&self, index: usize) -> usize {
        let held = |at: &usize| self.follows((*at).into()).contains(&true);
        let chain = std::iter::successors(Some(index), |at| self.tree.nodes[*at].parent);
        chain.take_while(held).take(MAX_SHARED_DEPTH + 1).count()
    }

    pub(crate) fn unshare(&mut self) -> bool {
        for index in 0..self.tree.nodes.len() {
            if self.shared_depth(index) > MAX_SHARED_DEPTH {
                return false;
            }
            let settled = self.tree.nodes[index].shares.as_ref();
            if !settled.is_some_and(|shares| shares.settled)
                || self.follows(index.into()).contains(&true)
            {
                continue;
            }
            let node = &mut self.tree.nodes[index];
            if let Some(shares) = &mut node.shares {
                shares.settled = false;
                node.style = shares.original.clone();
            }
            node.unlimited = true;
            self.tree.mark_dirty(index);
        }
        true
    }

    pub(crate) fn probe(
        &mut self,
        id: NodeId,
        inputs: LayoutInput,
        kids: Vec<usize>,
        placing: bool,
    ) -> Option<Box<Found>> {
        self.steps += 1 + kids.len();
        if self.steps > MAX_LAYOUT_STEPS {
            return None;
        }
        let own = std::mem::replace(&mut self.node_mut(id).children, kids);
        let held = self.probe.replace(Probe {
            placing,
            ..Probe::default()
        });
        let inputs = LayoutInput {
            run_mode: RunMode::PerformLayout,
            axis: RequestedAxis::Both,
            ..inputs
        };
        let output = compute_grid_layout(self, id, inputs);
        let probe = std::mem::replace(&mut self.probe, held)?;
        self.node_mut(id).children = own;
        let found = Found {
            output,
            info: probe.info?,
            places: probe.places,
        };
        Some(Box::new(found))
    }

    fn place(&mut self, id: NodeId, inputs: LayoutInput) -> Option<Box<DetailedGridInfo<String>>> {
        let kids = self.kids(id);
        let axes = self.follows(id);
        let counts = [
            self.node(id).style.grid_template_columns.len(),
            self.node(id).style.grid_template_rows.len(),
        ];
        for kid in &kids {
            let node = &mut self.tree.nodes[*kid];
            node.guise = None;
            if axes.contains(&true) {
                let mut guise = node.seen(|seen| &seen.grid).clone();
                if axes[ACROSS] {
                    within(&mut guise.grid_column, counts[ACROSS]);
                }
                if axes[DOWN] {
                    within(&mut guise.grid_row, counts[DOWN]);
                }
                node.guise = Some(Box::new(guise));
            }
        }
        let info = self.probe(id, inputs, kids.clone(), true)?.info;
        for (kid, item) in kids.iter().zip(&info.items) {
            let mut lines = [
                (item.column_start, item.column_end),
                (item.row_start, item.row_end),
            ]
            .map(|(start, end)| (usize::from(start) - 1, usize::from(end) - 1));
            for axis in [ACROSS, DOWN] {
                if axes[axis] {
                    let before = usize::from(tracks(&info, axis).negative_implicit_tracks);
                    let (start, end) = lines[axis];
                    let count = counts[axis].max(1);
                    let start = start.saturating_sub(before).min(count - 1);
                    let end = end.saturating_sub(before).clamp(start + 1, count);
                    lines[axis] = (start, end);
                }
            }
            self.tree.nodes[*kid].lines = lines;
        }
        let mut held = info;
        for (axis, tracks) in [&mut held.columns, &mut held.rows].into_iter().enumerate() {
            if axes[axis] {
                (tracks.negative_implicit_tracks, tracks.explicit_tracks) =
                    (0, counts[axis] as u16);
            }
        }
        for kid in kids {
            if self.follows(kid.into()).contains(&true) {
                self.settle(kid.into(), id, &held)?;
            }
        }
        Some(Box::new(held))
    }

    fn settle(
        &mut self,
        id: NodeId,
        lead: NodeId,
        around: &DetailedGridInfo<String>,
    ) -> Option<()> {
        let axes = self.follows(id);
        let style = &self.node(lead).style;
        let (gap, direction) = (style.gap, style.direction);
        let areas = style.grid_template_areas.as_ref();
        let areas = areas.map_or(Vec::new(), |areas| areas.areas.clone());
        let node = self.node_mut(id);
        let shares = node.shares.as_mut()?;
        shares.settled = true;
        let follows = shares.follows;
        for axis in [ACROSS, DOWN] {
            if !axes[axis] {
                continue;
            }
            let (start, end) = node.lines[axis];
            let around = tracks(around, axis);
            let names = (start..=end).map(|line| around.names_for_line(line).to_vec());
            let mut names: Vec<Vec<String>> = names.collect();
            let before = usize::from(around.negative_implicit_tracks);
            for area in &areas {
                let (from, to) = match axis {
                    ACROSS => (area.column_start, area.column_end),
                    _ => (area.row_start, area.row_end),
                };
                let line = |at: u16| usize::from(at) - 1 + before;
                let (from, to) = (line(from).max(start), line(to).min(end));
                if from < to {
                    names[from - start].push(format!("{}-start", area.name));
                    names[to - start].push(format!("{}-end", area.name));
                }
            }
            if axis == ACROSS && node.style.direction != direction {
                names.reverse();
            }
            free(&mut node.style, axis);
            let template = vec![GridTemplateComponent::Single(auto()); end - start];
            part(&mut node.style, axis, template);
            match axis {
                ACROSS => node.style.grid_template_column_names = names,
                _ => node.style.grid_template_row_names = names,
            }
            if follows[axis] {
                match axis {
                    ACROSS => node.style.gap.width = gap.width,
                    _ => node.style.gap.height = gap.height,
                }
            }
        }
        self.place(id, LayoutInput::HIDDEN).map(|_| ())
    }

    fn rims(&self, id: NodeId, axis: usize, width: Option<f32>, direction: Direction) -> [f32; 2] {
        let style = &self.node(id).style;
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let all = style.margin.resolve_or_zero(width, calc)
            + style.border.resolve_or_zero(width, calc)
            + style.padding.resolve_or_zero(width, calc);
        match (axis, direction) {
            (ACROSS, Direction::Rtl) => [all.right, all.left],
            (ACROSS, _) => [all.left, all.right],
            _ => [all.top, all.bottom],
        }
    }

    fn gap(&self, id: NodeId, axis: usize, room: Option<f32>) -> f32 {
        let gap = self.node(id).style.gap;
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        match axis {
            ACROSS => gap.width.resolve_or_zero(room, calc),
            _ => gap.height.resolve_or_zero(room, calc),
        }
    }

    fn direct(&self, id: NodeId) -> Vec<Item> {
        let item = |kid| Item {
            node: kid,
            lines: self.tree.nodes[kid].lines,
            extra: None,
            width: None,
            empty: false,
        };
        self.kids(id).into_iter().map(item).collect()
    }

    fn flat(&self, id: NodeId, axis: usize) -> Vec<Item> {
        let mut items = Vec::new();
        let gap = self.gap(id, axis, None);
        let direction = self.node(id).style.direction;
        for item in self.direct(id) {
            self.flatten(item, axis, (gap, direction), &mut items);
        }
        items
    }

    fn flatten(
        &self,
        item: Item,
        axis: usize,
        (gap, direction): (f32, Direction),
        items: &mut Vec<Item>,
    ) {
        let id = item.node.into();
        let inner = match self.follows(id)[axis] {
            true => self.direct(id),
            false => Vec::new(),
        };
        if inner.is_empty() {
            return items.push(item);
        }
        let base = item.extra.map_or([0.0; 2], |(_, extra)| extra);
        let edges = self.rims(id, axis, None, direction);
        let between = (self.gap(id, axis, None) - gap) / 2.0;
        let (first, last) = item.lines[axis];
        let turned = axis == ACROSS && self.node(id).style.direction != direction;
        let place = |(start, end): (usize, usize)| match turned {
            true => (last - end.min(last - first), last - start.min(last - first)),
            false => (first + start, first + end),
        };
        let opens = inner.iter().any(|kid| place(kid.lines[axis]).0 == first);
        let closes = inner.iter().any(|kid| place(kid.lines[axis]).1 >= last);
        if !(opens && closes) {
            let mut lines = item.lines;
            lines[axis] = match (opens, closes) {
                (true, _) => (last - 1, last),
                (_, true) => (first, first + 1),
                _ => (first, last),
            };
            let rim = |at: usize, open: bool| if open { 0.0 } else { base[at] + edges[at] };
            items.push(Item {
                lines,
                extra: Some((axis, [rim(0, opens), rim(1, closes)])),
                empty: true,
                ..item
            });
        }
        for kid in inner {
            let (start, end) = place(kid.lines[axis]);
            let mut lines = item.lines;
            lines[axis] = (start, end);
            let outer = [start == first, end == last];
            let side = |at: usize| match outer[at] {
                true => base[at] + edges[at],
                false => between,
            };
            let extra = Some((axis, [side(0), side(1)]));
            let deeper = Item {
                lines,
                extra,
                ..kid
            };
            self.flatten(deeper, axis, (gap, direction), items);
        }
    }

    fn dress(&mut self, id: NodeId, items: &[Item], counts: [Count; 2]) -> Vec<usize> {
        let rtl = self.node(id).style.direction == Direction::Rtl;
        for item in items {
            let axes = self.follows(item.node.into());
            let mut guise = self.tree.nodes[item.node].seen(|seen| &seen.grid).clone();
            if item.empty {
                guise = Style {
                    direction: guise.direction,
                    size: Size::zero(),
                    ..Style::default()
                };
            }
            for axis in [ACROSS, DOWN] {
                if axes[axis] && !item.empty {
                    free(&mut guise, axis);
                }
            }
            guise.grid_column = counts[ACROSS].lines(item.lines[ACROSS]);
            guise.grid_row = counts[DOWN].lines(item.lines[DOWN]);
            if let Some((axis, extra)) = item.extra {
                let calc = |handle, basis| self.tree.resolve(handle, basis);
                let margin = guise.margin.resolve_or_zero(None, calc);
                let margin = match axis {
                    ACROSS if rtl => Rect {
                        right: margin.right + extra[0],
                        left: margin.left + extra[1],
                        ..margin
                    },
                    ACROSS => Rect {
                        left: margin.left + extra[0],
                        right: margin.right + extra[1],
                        ..margin
                    },
                    _ => Rect {
                        top: margin.top + extra[0],
                        bottom: margin.bottom + extra[1],
                        ..margin
                    },
                };
                guise.margin = margin.map(LengthPercentageAuto::length);
            }
            if let Some(layout) = item.width {
                let edges = (layout.padding + layout.border).horizontal_axis_sum();
                let inner = match guise.box_sizing {
                    BoxSizing::BorderBox => layout.size.width,
                    BoxSizing::ContentBox => (layout.size.width - edges).max(0.0),
                };
                guise.size.width = Dimension::length(inner);
                let limit = LengthPercentageAuto::auto();
                (guise.min_size.width, guise.max_size.width) = (limit, limit);
            }
            self.tree.nodes[item.node].guise = Some(Box::new(guise));
        }
        items.iter().map(|item| item.node).collect()
    }

    fn share(&mut self, id: NodeId, axis: usize, columns: &[Line<f32>], along: &[Line<f32>]) {
        let direction = self.node(id).style.direction;
        for item in self.direct(id) {
            let kid = NodeId::from(item.node);
            if !self.follows(kid)[axis] {
                continue;
            }
            let (left, right) = item.lines[ACROSS];
            let area = |lines: &[Line<f32>]| {
                let start = lines.iter().map(|line| line.start).reduce(f32::min)?;
                Some(lines.iter().map(|line| line.end).reduce(f32::max)? - start)
            };
            let width = columns.get(left..right).and_then(area);
            let edges = self.rims(kid, axis, width, direction);
            let inner = width.map(|width| (width - edges[0] - edges[1]).max(0.0));
            let shares = self.node(kid).shares.as_ref();
            let follows = shares.is_some_and(|shares| shares.follows[axis]);
            let (start, end) = item.lines[axis];
            let own = along.get(start..end).unwrap_or_default();
            let gap = match own {
                [first, second, ..] if follows => between(first, second),
                _ => self.gap(kid, axis, inner.filter(|_| axis == ACROSS)),
            };
            let mut widths: Vec<f32> = own.iter().map(|track| track.end - track.start).collect();
            for (at, pair) in own.windows(2).enumerate() {
                let spare = (between(&pair[0], &pair[1]) - gap) / 2.0;
                widths[at] += spare;
                widths[at + 1] += spare;
            }
            if let Some(first) = widths.first_mut() {
                *first -= edges[0];
            }
            if let Some(last) = widths.last_mut() {
                *last -= edges[1];
            }
            for width in &mut widths {
                *width = width.max(0.0);
            }
            let node = self.node_mut(kid);
            if axis == ACROSS && node.style.direction != direction {
                widths.reverse();
            }
            part(&mut node.style, axis, sizes(&widths));
            if follows {
                match axis {
                    ACROSS => node.style.gap.width = LengthPercentage::length(gap),
                    _ => node.style.gap.height = LengthPercentage::length(gap),
                }
            }
        }
    }

    fn across(
        &mut self,
        id: NodeId,
        inputs: LayoutInput,
        counts: [Count; 2],
        only: bool,
    ) -> Option<Box<Across>> {
        let items = self.flat(id, ACROSS);
        let kids = self.dress(id, &items, counts);
        let found = self.probe(id, inputs, kids, false)?;
        let columns = found.info.columns;
        self.share(id, ACROSS, &columns.positions, &columns.positions);
        let mut places = found.places;
        if !only {
            let items = self.direct(id);
            let kids = self.dress(id, &items, [FIXED, counts[DOWN]]);
            let known = wide(inputs, found.output.size.width);
            let held = self.fix(id, ACROSS, &columns);
            let found = self.probe(id, known, kids, false);
            self.node_mut(id).style = *held;
            places = found?.places;
        }
        let across = Across {
            output: found.output,
            columns,
            places,
        };
        Some(Box::new(across))
    }

    pub(crate) fn fix(
        &mut self,
        id: NodeId,
        axis: usize,
        tracks: &DetailedGridTracksInfo<String>,
    ) -> Box<Style> {
        let style = &mut self.node_mut(id).style;
        let held = Box::new(style.clone());
        part(style, axis, sizes(&widths(tracks)));
        let lines = 0..=tracks.positions.len();
        let names = lines.map(|line| tracks.names_for_line(line).to_vec());
        match axis {
            ACROSS => style.grid_template_column_names = names.collect(),
            _ => style.grid_template_row_names = names.collect(),
        }
        held
    }

    fn pinned(&mut self, id: NodeId, places: &HashMap<usize, Layout>) -> Option<Vec<Item>> {
        let mut widths = places.clone();
        let mut left: Vec<usize> = self.kids(id);
        while let Some(kid) = left.pop() {
            let inner = NodeId::from(kid);
            if !self.follows(inner)[DOWN] || self.kids(inner).is_empty() {
                continue;
            }
            let width = widths.get(&kid)?.size.width;
            let known = wide(LayoutInput::HIDDEN, width);
            let placed = self.place(inner, known)?;
            let counts = [Count::of(&placed.columns), Count::of(&placed.rows)];
            widths.extend(self.across(inner, known, counts, false)?.places);
            left.extend(self.kids(inner));
        }
        let mut items = self.flat(id, DOWN);
        for item in &mut items {
            item.width = widths.get(&item.node).copied();
        }
        Some(items)
    }

    pub(crate) fn rows_within(&mut self, id: NodeId, inputs: LayoutInput) -> Option<f32> {
        if self.leads(id) || self.follows(id).contains(&true) {
            return None;
        }
        let kids = self.node(id).children.clone();
        let rows = self.probe(id, inputs, kids, false)?.info.rows.positions;
        Some(rows.last()?.end - rows.first()?.start)
    }

    pub(crate) fn grid(&mut self, id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        if self.leads(id) || self.follows(id).contains(&true) {
            return self.leading(id, inputs).unwrap_or(LayoutOutput::HIDDEN);
        }
        self.bare(id);
        let mut kids = self.node(id).children.iter();
        if kids.any(|kid| self.tree.nodes[*kid].leans) {
            return self.turned(id, inputs);
        }
        self.gridded(id, inputs)
    }

    pub(crate) fn any_turns(&self, id: NodeId) -> bool {
        let mut kids = self.node(id).children.iter();
        kids.any(|kid| self.tree.nodes[*kid].turns())
    }

    fn turned(&mut self, id: NodeId, mut inputs: LayoutInput) -> LayoutOutput {
        let node = self.node(id);
        let kids = node.children.clone();
        let own = node.style.size;
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let sized = own.maybe_resolve(inputs.parent_size, calc);
        let known = Size {
            width: inputs.known_dimensions.width.or(sized.width).is_some(),
            height: inputs.known_dimensions.height.or(sized.height).is_some(),
        };
        if inputs.run_mode != RunMode::PerformLayout {
            if known.width || !known.height {
                return self.gridded(id, inputs);
            }
            let found = self.probe(id, inputs, kids, false);
            return found.map_or(LayoutOutput::HIDDEN, |found| found.output);
        }
        if !known.height {
            let asked = LayoutInput {
                run_mode: RunMode::ComputeSize,
                axis: RequestedAxis::Both,
                ..inputs
            };
            let size = self.gridded(id, asked).size;
            inputs.known_dimensions.height = Some(size.height);
        }
        self.gridded(id, inputs)
    }

    fn leading(&mut self, id: NodeId, inputs: LayoutInput) -> Option<LayoutOutput> {
        let placed = self.place(id, inputs)?;
        let counts = [Count::of(&placed.columns), Count::of(&placed.rows)];
        if !self.leads(id) {
            let items = self.direct(id);
            self.dress(id, &items, counts);
            return Some(compute_grid_layout(self, id, inputs));
        }
        let sizing = inputs.run_mode == RunMode::ComputeSize;
        let down = self
            .kids(id)
            .iter()
            .any(|kid| self.follows((*kid).into())[DOWN]);
        let only = sizing && inputs.axis == RequestedAxis::Horizontal;
        let across = self.across(id, inputs, counts, only || !down)?;
        if only {
            return Some(across.output);
        }
        let known = wide(inputs, across.output.size.width);
        let held = self.fix(id, ACROSS, &across.columns);
        let output = self.downward(id, known, &across, counts[DOWN], down);
        self.node_mut(id).style = *held;
        let output = output?;
        if let DetailedLayoutInfo::Grid(found) = &self.node(id).grid
            && !sizing
        {
            let mut info = placed;
            info.columns.positions = found.columns.positions.clone();
            info.rows.positions = found.rows.positions.clone();
            self.node_mut(id).grid = DetailedLayoutInfo::Grid(info);
        }
        Some(output)
    }

    fn downward(
        &mut self,
        id: NodeId,
        mut inputs: LayoutInput,
        across: &Across,
        count: Count,
        down: bool,
    ) -> Option<LayoutOutput> {
        let mut counts = [FIXED, count];
        if down {
            let items = self.pinned(id, &across.places)?;
            let kids = self.dress(id, &items, counts);
            let found = self.probe(id, inputs, kids, false)?;
            if inputs.run_mode == RunMode::ComputeSize {
                return Some(found.output);
            }
            let rows = &found.info.rows;
            self.share(id, DOWN, &across.columns.positions, &rows.positions);
            self.fix(id, DOWN, rows);
            counts[DOWN] = FIXED;
            inputs.known_dimensions.height = Some(found.output.size.height);
        }
        let items = self.direct(id);
        self.dress(id, &items, counts);
        Some(compute_grid_layout(self, id, inputs))
    }
}

fn wide(inputs: LayoutInput, width: f32) -> LayoutInput {
    LayoutInput {
        known_dimensions: Size {
            width: Some(width),
            ..inputs.known_dimensions
        },
        ..inputs
    }
}

impl LayoutTree {
    pub(crate) fn lean(&mut self) {
        for index in (0..self.nodes.len()).rev() {
            let node = &self.nodes[index];
            let mut kids = node.children.iter();
            let around =
                node.style.display == Display::Grid && kids.any(|kid| self.nodes[*kid].leans);
            self.nodes[index].leans = around || node.turns() || node.ratio.is_some();
        }
    }
}

impl Node {
    pub(crate) fn refresh(&mut self) {
        let Some(shares) = &mut self.shares else {
            return;
        };
        let (gap, across) = (self.style.gap, &self.style.grid_template_columns);
        let down = &self.style.grid_template_rows;
        let cached = shares.cached.as_ref();
        if cached.is_some_and(|(held, [one, two])| *held == gap && one == across && two == down) {
            return;
        }
        shares.cached = Some((gap, [across.clone(), down.clone()]));
        self.forget();
    }

    fn turns(&self) -> bool {
        let sizing = self.seen.as_deref().and_then(|seen| seen.sizing.as_ref());
        sizing.is_some_and(|style| !style.size.width.is_auto())
    }

    pub(crate) fn item(&self) -> &Style {
        match &self.guise {
            Some(guise) => guise,
            None => self.seen(|seen| &seen.grid),
        }
    }
}
