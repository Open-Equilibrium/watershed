use crate::flex::Held;
use crate::floats::{self, Band, Floated};
use crate::length::Calcs;
use crate::limits::{self, Limits};
use crate::replaced::{Ask, Natural, shares};
use crate::seen::{self, Seen};
use crate::subgrid::{Probe, Shares};
use crate::table::Part;
use crate::units::{cut, nearest, raised};
use crate::{MAX_BOX_DEPTH, MAX_BOXES, MAX_LAYOUT_STEPS, style};
use serde_json::{Map, Value};
use std::cell::Cell;
use taffy::prelude::*;
use taffy::style::Direction;
use taffy::tree::{
    Baselines, LayoutInput, LayoutOutput, RequestedAxis, RunMode, ScrollableOverflow, SizingMode,
};
use taffy::{
    BlockContext, Cache, CacheTree, CalcHandle, DetailedGridInfo, DetailedLayoutInfo,
    LayoutBlockContainer, LayoutContainingBlock, LayoutFlexboxContainer, LayoutGridContainer,
    LayoutPartialTree, MaybeResolve, ResolveOrZero, TraversePartialTree, compute_block_layout,
    compute_cached_layout, compute_hidden_layout, compute_leaf_layout, compute_oof_layout,
    compute_root_layout,
};

pub const FIELDS: usize = 17;
const MEASURE_STEPS: usize = 20;
const SCANS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Available {
    Definite(f32),
    MinContent,
    MaxContent,
}

impl From<AvailableSpace> for Available {
    fn from(space: AvailableSpace) -> Self {
        match space {
            AvailableSpace::Definite(px) => Self::Definite(px),
            AvailableSpace::MinContent => Self::MinContent,
            AvailableSpace::MaxContent => Self::MaxContent,
        }
    }
}

impl From<Available> for AvailableSpace {
    fn from(space: Available) -> Self {
        match space {
            Available::Definite(px) => Self::Definite(px),
            Available::MinContent => Self::MinContent,
            Available::MaxContent => Self::MaxContent,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Measured {
    pub width: f32,
    pub height: f32,
    pub reach: f32,
    pub baseline: Option<f32>,
    pub floats: Vec<Floated>,
}

#[derive(Clone, Debug)]
pub struct Asked {
    pub known: [Option<f32>; 2],
    pub room: [Available; 2],
    pub basis: Option<f32>,
    pub around: Option<Vec<Band>>,
    pub floats: usize,
}

type Measure<'m> = dyn FnMut(usize, Asked) -> Measured + 'm;

pub(crate) struct Node {
    pub(crate) style: Style,
    pub(crate) seen: Option<Box<Seen>>,
    asked: Option<Box<Style>>,
    pub(crate) sized: Cell<bool>,
    natural: Option<Natural>,
    ratio: Option<f32>,
    limits: Option<Limits>,
    pub(crate) unlimited: bool,
    centers: bool,
    squeezes: bool,
    crosses: bool,
    contained: Size<Option<f32>>,
    room: Option<f32>,
    calcs: Calcs,
    measured: bool,
    floats: usize,
    pub(crate) children: Vec<usize>,
    pub(crate) parent: Option<usize>,
    pub(crate) cache: Cache,
    pub(crate) layout: Layout,
    pub(crate) inset: [f32; 2],
    pub(crate) legend: Option<usize>,
    pub(crate) part: Option<Part>,
    hoisted: Vec<NodeId>,
    pub(crate) grid: DetailedLayoutInfo<String>,
    tracks: usize,
    pub(crate) shares: Option<Box<Shares>>,
    pub(crate) guise: Option<Box<Style>>,
    pub(crate) lines: [(usize, usize); 2],
}

impl Node {
    fn dressed(index: usize, given: &Map<String, Value>) -> Self {
        let (style, calcs) = style::read(index, given);
        let natural = Natural::read(given);
        let own = seen::ratio(given);
        let ratio = natural.map_or(own, |natural| natural.ratio());
        let seen = seen::seen(&style, given, ratio);
        Self {
            asked: seen::asked(&style, seen.as_deref()),
            seen,
            sized: Cell::new(false),
            ratio: own.filter(|_| natural.is_none()),
            natural,
            limits: Limits::read(given),
            unlimited: true,
            centers: given.contains_key("centers"),
            squeezes: given.contains_key("squeezes") && shares(given, "width"),
            crosses: given.contains_key("crosses"),
            contained: contained(given),
            room: None,
            shares: Shares::read(given, &style),
            guise: None,
            lines: [(0, 1); 2],
            style,
            calcs,
            measured: false,
            floats: 0,
            children: Vec::new(),
            parent: None,
            cache: Cache::new(),
            layout: Layout::with_order(0),
            inset: [0.0; 2],
            legend: given
                .get("legend")
                .and_then(Value::as_u64)
                .map(|at| at as usize),
            part: Part::read(given),
            hoisted: Vec::new(),
            grid: DetailedLayoutInfo::None,
            tracks: 0,
        }
    }

    pub(crate) fn seen(&self, view: impl Fn(&Seen) -> &Style) -> &Style {
        self.seen.as_deref().map_or(&self.style, view)
    }
}

fn contained(given: &Map<String, Value>) -> Size<Option<f32>> {
    let kind = given.get("contain").and_then(Value::as_str);
    let held = |side: &str| {
        let size = given.get(side).and_then(Value::as_f64).unwrap_or(0.0);
        Some(size.clamp(0.0, 1e6) as f32)
    };
    Size {
        width: kind.and_then(|_| held("contain-intrinsic-width")),
        height: kind
            .filter(|kind| *kind == "size")
            .and_then(|_| held("contain-intrinsic-height")),
    }
}

pub struct LayoutTree {
    pub(crate) nodes: Vec<Node>,
    floating: bool,
}

impl LayoutTree {
    pub fn new(boxes: &Value) -> Option<Self> {
        let boxes = boxes.as_array()?;
        if boxes.is_empty() || boxes.len() > MAX_BOXES {
            return None;
        }
        let nodes = boxes.iter().enumerate().map(|(index, given)| {
            let children = given["c"].as_array()?.iter();
            Some(Node {
                measured: given["m"] == true,
                floats: (given["f"].as_u64().unwrap_or(0) as usize).min(MAX_BOXES),
                children: children
                    .map(|child| usize::try_from(child.as_u64()?).ok())
                    .collect::<Option<_>>()?,
                ..Node::dressed(index, given["s"].as_object()?)
            })
        });
        let mut tree = Self {
            nodes: nodes.collect::<Option<_>>()?,
            floating: false,
        };
        tree.adopt()?;
        Some(tree)
    }

    fn adopt(&mut self) -> Option<()> {
        let mut depths = vec![0; self.nodes.len()];
        for index in 0..self.nodes.len() {
            if index > 0 && self.nodes[index].parent.is_none() || depths[index] > MAX_BOX_DEPTH {
                return None;
            }
            for child in self.nodes[index].children.clone() {
                let orphan = child > index && self.nodes.get(child)?.parent.is_none();
                if !orphan {
                    return None;
                }
                self.nodes[child].parent = Some(index);
                depths[child] = depths[index] + 1;
            }
        }
        Some(())
    }

    pub fn set_style(&mut self, index: usize, style: &Value) -> Option<()> {
        let node = self.nodes.get_mut(index)?;
        let dressed = Node::dressed(index, style.as_object()?);
        (node.style, node.calcs, node.seen) = (dressed.style, dressed.calcs, dressed.seen);
        (node.natural, node.ratio) = (dressed.natural, dressed.ratio);
        (node.centers, node.squeezes) = (dressed.centers, dressed.squeezes);
        (node.contained, node.crosses) = (dressed.contained, dressed.crosses);
        node.asked = dressed.asked;
        (node.limits, node.legend) = (dressed.limits, dressed.legend);
        (node.part, node.shares) = (dressed.part, dressed.shares);
        self.mark_dirty(index);
        Some(())
    }

    pub fn mark_dirty(&mut self, index: usize) {
        let mut at = Some(index);
        while let Some(node) = at.and_then(|index| self.nodes.get_mut(index)) {
            node.cache.clear();
            node.unlimited = true;
            at = node.parent;
        }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub(crate) fn resolve(&self, handle: CalcHandle, basis: f32) -> f32 {
        let node = self.nodes.get(Calcs::owner(handle));
        node.map_or(0.0, |node| node.calcs.resolve(handle, basis))
    }

    pub fn compute(
        &mut self,
        room: [Available; 2],
        fit: bool,
        measure: &mut Measure<'_>,
    ) -> Option<()> {
        let [width, height] = room.map(AvailableSpace::from);
        let room = Size { width, height };
        let floats = |node: &Node| node.floats > 0 || node.style.float.is_floated();
        self.floating = self.nodes.iter().any(floats);
        if self.floating {
            for node in &mut self.nodes {
                node.cache.clear();
            }
        }
        let mut pass = Pass {
            tree: self,
            measure,
            steps: 0,
            asking: false,
            held: Held::default(),
            probe: None,
        };
        if !pass.unshare() {
            return None;
        }
        pass.limit();
        match fit {
            true => pass.fitted(room),
            false => compute_root_layout(&mut pass, 0_usize.into(), room),
        }
        if pass.steps > MAX_LAYOUT_STEPS {
            for node in &mut self.nodes {
                node.cache.clear();
            }
            return None;
        }
        Some(())
    }

    pub fn write(&self, out: &mut [f32]) {
        for (index, node) in self.nodes.iter().enumerate() {
            let layout = &node.layout;
            let (border, padding) = (layout.border, layout.padding);
            let content = layout.scrollable_overflow_rect;
            let inner = layout.size.width - border.left - border.right;
            let across = match node.style.direction {
                Direction::Ltr => content.right(),
                Direction::Rtl => inner - content.left(),
            };
            let parent = node.parent.map_or(-1.0, |parent| parent as f32);
            let slot = &mut out[index * FIELDS..(index + 1) * FIELDS];
            slot.copy_from_slice(&[
                parent,
                layout.location.x,
                layout.location.y,
                layout.size.width,
                layout.size.height,
                across,
                content.bottom(),
                border.left,
                border.top,
                border.right,
                border.bottom,
                padding.left,
                padding.top,
                padding.right,
                padding.bottom,
                node.inset[0],
                node.inset[1],
            ]);
        }
        for (index, node) in self.nodes.iter().enumerate() {
            for hoisted in &node.hoisted {
                out[usize::from(*hoisted) * FIELDS] = index as f32;
            }
        }
    }
}

pub(crate) struct Pass<'t, 'm, 'f> {
    pub(crate) tree: &'t mut LayoutTree,
    measure: &'m mut Measure<'f>,
    pub(crate) steps: usize,
    asking: bool,
    pub(crate) held: Held,
    pub(crate) probe: Option<Probe>,
}

impl Pass<'_, '_, '_> {
    pub(crate) fn node(&self, id: NodeId) -> &Node {
        &self.tree.nodes[usize::from(id)]
    }

    pub(crate) fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.tree.nodes[usize::from(id)]
    }

    fn limit(&mut self) {
        for index in (0..self.tree.nodes.len()).rev() {
            let node = &mut self.tree.nodes[index];
            let Some(limits) = node.limits.filter(|_| node.unlimited) else {
                continue;
            };
            node.unlimited = false;
            limits.free(&mut node.style);
            let found = limits.measured(|space| self.content_width(index.into(), space));
            let node = &mut self.tree.nodes[index];
            limits::hold(&mut node.style, node.seen.as_deref_mut(), found);
            node.asked = seen::asked(&node.style, node.seen.as_deref());
            node.cache.clear();
        }
    }

    fn content_width(&mut self, id: NodeId, width: AvailableSpace) -> f32 {
        let inputs = LayoutInput {
            parent_size: Size::NONE,
            available_space: Size {
                width,
                height: AvailableSpace::MaxContent,
            },
            known_dimensions: Size::NONE,
            known_dimensions_are_definite: Size {
                width: true,
                height: true,
            },
            sizing_mode: SizingMode::ContentSize,
            axis: RequestedAxis::Horizontal,
            run_mode: RunMode::ComputeSize,
            vertical_margins_are_collapsible: Line::FALSE,
        };
        let wide = self.child(id, inputs, None).size.width;
        let style = &self.node(id).style;
        if style.box_sizing == BoxSizing::BorderBox {
            return wide;
        }
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let padding = style.padding.resolve_or_zero(None, calc);
        let border = style.border.resolve_or_zero(None, calc);
        (wide - (padding + border).horizontal_axis_sum()).max(0.0)
    }

    fn fitted(&mut self, room: Size<AvailableSpace>) {
        let root = NodeId::from(0_usize);
        let style = self.node(root).style.clone();
        let parent = room.into_options();
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let padding = style.padding.resolve_or_zero(parent.width, calc);
        let border = style.border.resolve_or_zero(parent.width, calc);
        let margin = style.margin.resolve_or_zero(parent.width, calc);
        let (edge, away) = (
            (padding + border).horizontal_axis_sum(),
            margin.horizontal_axis_sum(),
        );
        let mut inputs = LayoutInput {
            parent_size: parent,
            available_space: Size {
                width: room
                    .width
                    .map_definite_value(|width| (width - away).max(0.0)),
                height: room.height,
            },
            known_dimensions: Size::NONE,
            known_dimensions_are_definite: Size {
                width: true,
                height: true,
            },
            sizing_mode: SizingMode::InherentSize,
            axis: RequestedAxis::Both,
            run_mode: RunMode::PerformLayout,
            vertical_margins_are_collapsible: Line::FALSE,
        };
        if self.node(root).natural.is_some() {
            let output = self.child(root, inputs, None);
            let layout = Layout {
                size: output.size,
                padding,
                border,
                margin,
                ..Layout::with_order(0)
            };
            self.node_mut(root).layout = layout;
            return;
        }
        let sized = style.size.width.maybe_resolve(parent.width, calc);
        if sized.is_some() {
            return compute_root_layout(self, root, room);
        }
        inputs.run_mode = RunMode::ComputeSize;
        let mut wide = |width: AvailableSpace| {
            let available_space = Size {
                width,
                ..inputs.available_space
            };
            let inputs = LayoutInput {
                available_space,
                ..inputs
            };
            self.child(root, inputs, None).size.width
        };
        let most = wide(AvailableSpace::MaxContent);
        let asked = style.size.width;
        let width = match inputs.available_space.width {
            _ if asked == Dimension::min_content() => wide(AvailableSpace::MinContent),
            _ if asked == Dimension::max_content() => most,
            AvailableSpace::Definite(room) if asked.is_stretch() => room,
            AvailableSpace::MaxContent => most,
            AvailableSpace::Definite(room) if most <= room => most,
            AvailableSpace::Definite(room) => wide(AvailableSpace::MinContent).max(room).min(most),
            AvailableSpace::MinContent => wide(AvailableSpace::MinContent),
        };
        let inner = match style.box_sizing {
            BoxSizing::BorderBox => width,
            BoxSizing::ContentBox => (width - edge).max(0.0),
        };
        self.node_mut(root).style.size.width = Dimension::length(inner);
        compute_root_layout(self, root, room);
        self.node_mut(root).style = style;
    }

    pub(crate) fn inner_room(&self, id: NodeId, inputs: LayoutInput) -> Option<f32> {
        let style = &self.node(id).style;
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let parent = inputs.parent_size.width;
        let edges = style.padding.resolve_or_zero(parent, calc)
            + style.border.resolve_or_zero(parent, calc);
        let edges = edges.horizontal_axis_sum();
        let sized = style.size.width.maybe_resolve(parent, calc);
        let sized = sized.map(|width| match style.box_sizing {
            BoxSizing::BorderBox => width,
            BoxSizing::ContentBox => width + edges,
        });
        let known = inputs.known_dimensions.width.or(sized);
        let outer = known.or(inputs.available_space.width.into_option())?;
        Some((outer - edges).max(0.0))
    }

    fn replaced(&mut self, id: NodeId, inputs: LayoutInput) -> Option<LayoutOutput> {
        let node = self.node(id);
        let parent = node.parent.map(|parent| &self.tree.nodes[parent]);
        let around = parent.and_then(|parent| parent.room);
        let ask = Ask {
            known: inputs.known_dimensions,
            parent: inputs.parent_size,
            room: inputs.available_space.width,
            around,
            sizing: if node.style.position == Position::Absolute {
                SizingMode::InherentSize
            } else {
                inputs.sizing_mode
            },
            column: parent.is_some_and(|parent| {
                use FlexDirection::{Column, ColumnReverse};
                matches!(parent.style.flex_direction, Column | ColumnReverse)
            }),
        };
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let size = node.natural?.size(&node.style, &ask, calc);
        Some(LayoutOutput::from_outer_size(size))
    }

    fn child(
        &mut self,
        id: NodeId,
        mut inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        if inputs.run_mode == RunMode::PerformHiddenLayout {
            return compute_hidden_layout(self, id);
        }
        inputs.known_dimensions = inputs.known_dimensions.map(|px| px.map(nearest));
        if let Some(output) = self.replaced(id, inputs) {
            return output;
        }
        let inputs = self.squeezed(id, inputs);
        match self.node(id).ratio {
            Some(ratio) => self.shaped(id, inputs, block, ratio),
            None => self.inside(id, inputs, block),
        }
    }

    fn squeezed(&self, id: NodeId, mut inputs: LayoutInput) -> LayoutInput {
        let squeezed = inputs.available_space.width == AvailableSpace::MinContent
            && inputs.parent_size.width.is_none();
        if self.node(id).squeezes && squeezed && inputs.known_dimensions.width.is_none() {
            inputs.known_dimensions.width = Some(0.0);
        }
        self.contained(id, inputs)
    }

    fn contained(&self, id: NodeId, mut inputs: LayoutInput) -> LayoutInput {
        let node = self.node(id);
        let Size { width, height } = node.contained;
        if width.is_none() {
            return inputs;
        }
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let parent = inputs.parent_size;
        let edges = node.style.padding.resolve_or_zero(parent.width, calc)
            + node.style.border.resolve_or_zero(parent.width, calc);
        let (edges, known) = (edges.sum_axes(), &mut inputs.known_dimensions);
        let auto = node.style.size.maybe_resolve(parent, calc);
        if inputs.available_space.width.into_option().is_none() && auto.width.is_none() {
            known.width = known.width.or(width.map(|width| width + edges.width));
        }
        if auto.height.is_none() {
            known.height = known.height.or(height.map(|height| height + edges.height));
        }
        inputs
    }

    pub(crate) fn inside(
        &mut self,
        id: NodeId,
        inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        if self.node(id).style.display == Display::Flex {
            self.node_mut(id).room = self.inner_room(id, inputs);
        }
        self.node_mut(id).refresh();
        if self.tree.floating && block.is_some() {
            return self.fresh(id, inputs, block);
        }
        compute_cached_layout(self, id, inputs, |pass, id, inputs| {
            pass.fresh(id, inputs, block)
        })
    }

    pub(crate) fn fresh(
        &mut self,
        id: NodeId,
        inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        let node = self.node(id);
        self.steps += 1 + node.children.len() + node.tracks + self.spanned(id);
        if self.steps > MAX_LAYOUT_STEPS {
            return LayoutOutput::HIDDEN;
        }
        let node = self.node(id);
        let mut output = match (node.part.clone(), node.legend) {
            (Some(Part::Table(grid)), _) => self.tabled(id, inputs, &grid),
            (_, Some(at)) if at < node.children.len() => self.framed(id, inputs, block, at),
            _ => self.boxed(id, inputs, block),
        };
        if inputs.run_mode == RunMode::PerformLayout {
            compute_oof_layout(self, id, &mut output);
        }
        output
    }

    pub(crate) fn boxed(
        &mut self,
        id: NodeId,
        inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        let inputs = self.fitting(id, inputs);
        let node = self.node(id);
        match (node.style.display, node.children.is_empty()) {
            (Display::None, _) => compute_hidden_layout(self, id),
            (Display::Flex, false) => self.flexible(id, inputs),
            (Display::Grid, false) => {
                let asking = inputs.run_mode == RunMode::ComputeSize;
                let outer = std::mem::replace(&mut self.asking, asking);
                let held = self.bounded(id, inputs);
                let output = self.grid(id, inputs);
                if let Some([columns, rows]) = held {
                    let style = &mut self.node_mut(id).style;
                    (style.grid_template_columns, style.grid_template_rows) = (columns, rows);
                }
                self.asking = outer;
                output
            }
            (Display::Block, false) => compute_block_layout(self, id, inputs, block),
            (Display::FlowRoot, false) => compute_block_layout(self, id, inputs, None),
            (_, true) => self.leaf(id, inputs, block),
        }
    }

    fn fitting(&mut self, id: NodeId, mut inputs: LayoutInput) -> LayoutInput {
        let node = self.node(id);
        let style = &node.style;
        let boxes = style.display != Display::None && !node.children.is_empty();
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let sized = style
            .size
            .width
            .maybe_resolve(inputs.parent_size.width, calc);
        let known = inputs.known_dimensions.width.or(sized);
        let (AvailableSpace::Definite(room), true, None) =
            (inputs.available_space.width, boxes, known)
        else {
            return inputs;
        };
        let mut wide = |width: AvailableSpace| {
            let available_space = Size {
                width,
                ..inputs.available_space
            };
            let inputs = LayoutInput {
                available_space,
                run_mode: RunMode::ComputeSize,
                axis: RequestedAxis::Horizontal,
                ..inputs
            };
            self.child(id, inputs, None).size.width
        };
        let most = wide(AvailableSpace::MaxContent);
        inputs.known_dimensions.width = Some(match most <= room {
            true => most,
            false => wide(AvailableSpace::MinContent).max(room),
        });
        inputs
    }

    fn direction(&self, node: &Node) -> Direction {
        let parent = node.parent.map(|parent| &self.tree.nodes[parent]);
        parent.map_or(Direction::Ltr, |parent| parent.style.direction)
    }

    fn leaf(
        &mut self,
        id: NodeId,
        inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        let around = block
            .as_deref()
            .map(|block| match block.has_active_floats(0.0) {
                true => floats::bands(block),
                false => Vec::new(),
            });
        let beside = around.as_ref().map_or(0, Vec::len);
        self.steps += beside + beside * beside / SCANS;
        if self.steps > MAX_LAYOUT_STEPS {
            return LayoutOutput::HIDDEN;
        }
        let node = &self.tree.nodes[usize::from(id)];
        let (measure, steps) = (&mut *self.measure, &mut self.steps);
        let (mut baseline, mut tall, mut reach, mut placed) = (None, 0.0, 0.0, Vec::new());
        let fixed = match node.crosses {
            true => {
                let resolve = |handle, basis| self.tree.resolve(handle, basis);
                let sized = node.style.size.maybe_resolve(inputs.parent_size, resolve);
                inputs.known_dimensions.or(sized)
            }
            false => Size {
                height: None,
                ..inputs.known_dimensions
            },
        };
        let mut output = compute_leaf_layout(
            inputs,
            &node.style,
            |handle, basis| self.tree.resolve(handle, basis),
            |known, available| {
                if !node.measured {
                    return Size {
                        width: known.width.unwrap_or(0.0),
                        height: known.height.unwrap_or(0.0),
                    };
                }
                *steps += MEASURE_STEPS;
                let held = |fixed: Option<f32>, room: AvailableSpace| fixed.and(room.into_option());
                let mut asked = [
                    known.width.or(held(fixed.width, available.width)),
                    known.height.or(held(fixed.height, available.height)),
                ];
                if node.crosses {
                    asked = [
                        held(fixed.width, available.width),
                        held(fixed.height, available.height),
                    ];
                }
                let measured = measure(
                    usize::from(id),
                    Asked {
                        known: asked,
                        room: [available.width.into(), available.height.into()],
                        basis: inputs.parent_size.height,
                        around: around.clone(),
                        floats: node.floats,
                    },
                );
                baseline = measured.baseline.map(extent);
                tall = extent(measured.height);
                reach = extent(measured.reach);
                let deep = match around {
                    Some(_) => tall,
                    None => tall.max(extent(floats::bottom(&measured.floats))),
                };
                placed = measured.floats;
                Size {
                    width: known.width.unwrap_or(raised(extent(measured.width))),
                    height: known.height.unwrap_or(deep),
                }
            },
        );
        if let Some(baseline) = baseline {
            let from = if node.centers {
                let calc = |handle, basis| self.tree.resolve(handle, basis);
                let parent = inputs.parent_size.width;
                let border = node.style.border.resolve_or_zero(parent, calc);
                let padding = node.style.padding.resolve_or_zero(parent, calc);
                let edges = border + padding;
                let inner = output.size.height - edges.vertical_axis_sum();
                edges.top + (inner - tall) / 2.0
            } else {
                0.0
            };
            output.baselines = Baselines::from_first(Some(from + baseline));
        }
        if reach > output.size.width {
            output.scrollable_overflow_rect = reached(&output, self.direction(node), reach);
        }
        if let Some(block) = block {
            floats::place(block, &placed);
        }
        output
    }
}

fn reached(output: &LayoutOutput, direction: Direction, reach: f32) -> ScrollableOverflow {
    let held = output.scrollable_overflow_rect;
    let mut rect = held.rect();
    match direction {
        Direction::Ltr => rect.right = rect.right.max(reach),
        Direction::Rtl => rect.left = rect.left.min(output.size.width - reach),
    }
    ScrollableOverflow::new(rect, held.is_reversed())
}

fn extent(px: f32) -> f32 {
    if px.is_finite() { px.max(0.0) } else { 0.0 }
}

impl TraversePartialTree for Pass<'_, '_, '_> {
    type ChildIter<'a>
        = std::iter::Map<std::slice::Iter<'a, usize>, fn(&usize) -> NodeId>
    where
        Self: 'a;

    fn child_ids(&self, id: NodeId) -> Self::ChildIter<'_> {
        self.node(id).children.iter().map(|child| (*child).into())
    }

    fn child_count(&self, id: NodeId) -> usize {
        self.node(id).children.len()
    }

    fn get_child_id(&self, id: NodeId, index: usize) -> NodeId {
        self.node(id).children[index].into()
    }
}

impl LayoutPartialTree for Pass<'_, '_, '_> {
    type CoreContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type CustomIdent = String;

    fn get_core_container_style(&self, id: NodeId) -> &Style {
        &self.node(id).style
    }

    fn set_unrounded_layout(&mut self, id: NodeId, layout: &Layout) {
        if let Some(probe) = &mut self.probe {
            probe.places.insert(id.into(), *layout);
            return;
        }
        let spreads = self
            .node(id)
            .parent
            .is_some_and(|parent| self.spreads(parent.into()));
        let place = |at: f32| if spreads { at } else { cut(at) };
        let location = layout.location.map(place);
        self.node_mut(id).layout = Layout {
            location,
            ..*layout
        };
    }

    fn resolve_calc_value(&self, handle: CalcHandle, basis: f32) -> f32 {
        self.tree.resolve(handle, basis)
    }

    fn compute_child_layout(&mut self, id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        let Some(mut probe) = self.probe.take() else {
            let known_dimensions = self.held.hold(id, inputs.known_dimensions);
            let inputs = LayoutInput {
                known_dimensions,
                ..inputs
            };
            return self.child(id, inputs, None);
        };
        if inputs.run_mode == RunMode::PerformLayout {
            let known = inputs.known_dimensions;
            probe.known.push((id.into(), known));
            if let (Some(width), Some(height)) = (known.width, known.height) {
                self.probe = Some(probe);
                return LayoutOutput::from_outer_size(Size { width, height });
            }
        }
        let asked = probe.asks(inputs);
        let output = asked.map_or(LayoutOutput::HIDDEN, |inputs| self.child(id, inputs, None));
        self.probe = Some(probe);
        output
    }
}

impl LayoutContainingBlock for Pass<'_, '_, '_> {
    type OofItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_oof_item_style(&self, id: NodeId) -> &Style {
        self.node(id).seen(|seen| &seen.loose)
    }

    fn clear_hoisted_children(&mut self, id: NodeId) {
        self.node_mut(id).hoisted.clear();
    }

    fn add_hoisted_children(&mut self, id: NodeId, hoisted: &[NodeId]) {
        self.node_mut(id).hoisted.extend_from_slice(hoisted);
    }

    fn get_detailed_layout_info(&self, id: NodeId) -> &DetailedLayoutInfo<String> {
        &self.node(id).grid
    }
}

impl CacheTree for Pass<'_, '_, '_> {
    fn cache_get(&self, id: NodeId, input: &LayoutInput) -> Option<LayoutOutput> {
        self.node(id).cache.get(input)
    }

    fn cache_store(&mut self, id: NodeId, input: &LayoutInput, output: LayoutOutput) {
        self.node_mut(id).cache.store(input, output);
    }

    fn cache_clear(&mut self, id: NodeId) {
        self.node_mut(id).cache.clear();
    }
}

impl LayoutBlockContainer for Pass<'_, '_, '_> {
    type BlockContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type BlockItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_block_container_style(&self, id: NodeId) -> &Style {
        &self.node(id).style
    }

    fn get_block_child_style(&self, id: NodeId) -> &Style {
        self.node(id).seen(|seen| &seen.block)
    }

    fn compute_block_child_layout(
        &mut self,
        id: NodeId,
        inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        self.child(id, inputs, block)
    }
}

impl LayoutFlexboxContainer for Pass<'_, '_, '_> {
    type FlexboxContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type FlexboxItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_flexbox_container_style(&self, id: NodeId) -> &Style {
        &self.node(id).style
    }

    fn get_flexbox_child_style(&self, id: NodeId) -> &Style {
        self.node(id).seen(|seen| &seen.flex)
    }
}

impl LayoutGridContainer for Pass<'_, '_, '_> {
    type GridContainerStyle<'a>
        = &'a Style
    where
        Self: 'a;
    type GridItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_grid_container_style(&self, id: NodeId) -> &Style {
        &self.node(id).style
    }

    fn get_grid_child_style(&self, id: NodeId) -> &Style {
        let node = self.node(id);
        let sized = node.sized.replace(true);
        let own = node.guise.is_none();
        let asked = node.asked.as_deref().filter(|_| self.asking);
        let first = node.seen.as_deref().and_then(|seen| seen.sizing.as_ref());
        asked
            .or(first.filter(|_| !sized))
            .filter(|_| own)
            .unwrap_or(node.item())
    }

    fn set_detailed_grid_info(&mut self, id: NodeId, info: DetailedGridInfo<String>) {
        let tracks = info.rows.positions.len() + info.columns.positions.len();
        self.steps += tracks;
        if let Some(probe) = &mut self.probe {
            probe.info = Some(info);
            return;
        }
        let node = self.node_mut(id);
        node.tracks = tracks;
        node.grid = DetailedLayoutInfo::Grid(Box::new(info));
    }
}
