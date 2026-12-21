use crate::length::Calcs;
use crate::{MAX_BOX_DEPTH, MAX_BOXES, MAX_LAYOUT_STEPS, style};
use serde_json::Value;
use taffy::prelude::*;
use taffy::tree::{Baselines, LayoutInput, LayoutOutput, RunMode};
use taffy::{
    BlockContext, Cache, CacheTree, CalcHandle, DetailedGridInfo, DetailedLayoutInfo,
    LayoutBlockContainer, LayoutContainingBlock, LayoutFlexboxContainer, LayoutGridContainer,
    LayoutPartialTree, TraversePartialTree, compute_block_layout, compute_cached_layout,
    compute_flexbox_layout, compute_grid_layout, compute_hidden_layout, compute_leaf_layout,
    compute_oof_layout, compute_root_layout,
};

pub const FIELDS: usize = 15;
const MEASURE_STEPS: usize = 20;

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

#[derive(Clone, Copy, Debug, Default)]
pub struct Measured {
    pub width: f32,
    pub height: f32,
    pub baseline: Option<f32>,
}

type Measure<'m> = dyn FnMut(usize, [Option<f32>; 2], [Available; 2]) -> Measured + 'm;

struct Node {
    style: Style,
    calcs: Calcs,
    measured: bool,
    children: Vec<usize>,
    parent: Option<usize>,
    cache: Cache,
    layout: Layout,
    hoisted: Vec<NodeId>,
    grid: DetailedLayoutInfo<String>,
    tracks: usize,
}

pub struct LayoutTree {
    nodes: Vec<Node>,
}

impl LayoutTree {
    pub fn new(boxes: &Value) -> Option<Self> {
        let boxes = boxes.as_array()?;
        if boxes.is_empty() || boxes.len() > MAX_BOXES {
            return None;
        }
        let nodes = boxes.iter().enumerate().map(|(index, given)| {
            let (style, calcs) = style::read(index, given["s"].as_object()?);
            let children = given["c"].as_array()?.iter();
            Some(Node {
                style,
                calcs,
                measured: given["m"] == true,
                children: children
                    .map(|child| usize::try_from(child.as_u64()?).ok())
                    .collect::<Option<_>>()?,
                parent: None,
                cache: Cache::new(),
                layout: Layout::with_order(0),
                hoisted: Vec::new(),
                grid: DetailedLayoutInfo::None,
                tracks: 0,
            })
        });
        let mut tree = Self {
            nodes: nodes.collect::<Option<_>>()?,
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
        (node.style, node.calcs) = style::read(index, style.as_object()?);
        self.mark_dirty(index);
        Some(())
    }

    pub fn mark_dirty(&mut self, index: usize) {
        let mut at = Some(index);
        while let Some(node) = at.and_then(|index| self.nodes.get_mut(index)) {
            node.cache.clear();
            at = node.parent;
        }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    fn resolve(&self, handle: CalcHandle, basis: f32) -> f32 {
        let node = self.nodes.get(Calcs::owner(handle));
        node.map_or(0.0, |node| node.calcs.resolve(handle, basis))
    }

    pub fn compute(&mut self, room: [Available; 2], measure: &mut Measure<'_>) -> Option<()> {
        let [width, height] = room.map(AvailableSpace::from);
        let mut pass = Pass {
            tree: self,
            measure,
            steps: 0,
        };
        compute_root_layout(&mut pass, 0_usize.into(), Size { width, height });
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
            let parent = node.parent.map_or(-1.0, |parent| parent as f32);
            let slot = &mut out[index * FIELDS..(index + 1) * FIELDS];
            slot.copy_from_slice(&[
                parent,
                layout.location.x,
                layout.location.y,
                layout.size.width,
                layout.size.height,
                content.right(),
                content.bottom(),
                border.left,
                border.top,
                border.right,
                border.bottom,
                padding.left,
                padding.top,
                padding.right,
                padding.bottom,
            ]);
        }
        for (index, node) in self.nodes.iter().enumerate() {
            for hoisted in &node.hoisted {
                out[usize::from(*hoisted) * FIELDS] = index as f32;
            }
        }
    }
}

struct Pass<'t, 'm, 'f> {
    tree: &'t mut LayoutTree,
    measure: &'m mut Measure<'f>,
    steps: usize,
}

impl Pass<'_, '_, '_> {
    fn node(&self, id: NodeId) -> &Node {
        &self.tree.nodes[usize::from(id)]
    }

    fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.tree.nodes[usize::from(id)]
    }

    fn child(
        &mut self,
        id: NodeId,
        inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
    ) -> LayoutOutput {
        if inputs.run_mode == RunMode::PerformHiddenLayout {
            return compute_hidden_layout(self, id);
        }
        compute_cached_layout(self, id, inputs, |pass, id, inputs| {
            let node = pass.node(id);
            pass.steps += 1 + node.children.len() + node.tracks;
            if pass.steps > MAX_LAYOUT_STEPS {
                return LayoutOutput::HIDDEN;
            }
            let display = pass.node(id).style.display;
            let mut output = match (display, pass.node(id).children.is_empty()) {
                (Display::None, _) => compute_hidden_layout(pass, id),
                (Display::Flex, false) => compute_flexbox_layout(pass, id, inputs),
                (Display::Grid, false) => compute_grid_layout(pass, id, inputs),
                (Display::Block, false) => compute_block_layout(pass, id, inputs, block),
                (Display::FlowRoot, false) => compute_block_layout(pass, id, inputs, None),
                (_, true) => pass.leaf(id, inputs),
            };
            if inputs.run_mode == RunMode::PerformLayout {
                compute_oof_layout(pass, id, &mut output);
            }
            output
        })
    }

    fn leaf(&mut self, id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        let node = &self.tree.nodes[usize::from(id)];
        let (measure, steps) = (&mut *self.measure, &mut self.steps);
        let mut baseline = None;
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
                let measured = measure(
                    usize::from(id),
                    [known.width, known.height],
                    [available.width.into(), available.height.into()],
                );
                baseline = measured.baseline.map(extent);
                Size {
                    width: known.width.unwrap_or(extent(measured.width)),
                    height: known.height.unwrap_or(extent(measured.height)),
                }
            },
        );
        if let Some(baseline) = baseline {
            output.baselines = Baselines::from_first(Some(baseline));
        }
        output
    }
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
        self.node_mut(id).layout = *layout;
    }

    fn resolve_calc_value(&self, handle: CalcHandle, basis: f32) -> f32 {
        self.tree.resolve(handle, basis)
    }

    fn compute_child_layout(&mut self, id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        self.child(id, inputs, None)
    }
}

impl LayoutContainingBlock for Pass<'_, '_, '_> {
    type OofItemStyle<'a>
        = &'a Style
    where
        Self: 'a;

    fn get_oof_item_style(&self, id: NodeId) -> &Style {
        &self.node(id).style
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
        &self.node(id).style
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
        &self.node(id).style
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
        &self.node(id).style
    }

    fn set_detailed_grid_info(&mut self, id: NodeId, info: DetailedGridInfo<String>) {
        let tracks = info.rows.positions.len() + info.columns.positions.len();
        self.steps += tracks;
        let node = self.node_mut(id);
        node.tracks = tracks;
        node.grid = DetailedLayoutInfo::Grid(Box::new(info));
    }
}
