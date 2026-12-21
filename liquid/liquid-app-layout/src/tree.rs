use crate::style::{Expr, Reader};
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

#[derive(Clone, Copy, Debug, Default)]
pub struct Measured {
    pub width: f32,
    pub height: f32,
    pub baseline: Option<f32>,
}

type Measure<'m> = dyn FnMut(usize, [Option<f32>; 2], [Available; 2]) -> Measured + 'm;

struct Node {
    style: Style,
    measured: bool,
    children: Vec<usize>,
    parent: Option<usize>,
    cache: Cache,
    layout: Layout,
    hoisted: Vec<NodeId>,
    grid: DetailedLayoutInfo<String>,
}

pub struct LayoutTree {
    nodes: Vec<Node>,
    calcs: Vec<Expr>,
}

impl LayoutTree {
    pub fn new(nodes: &Value) -> Option<Self> {
        let mut tree = Self {
            nodes: Vec::new(),
            calcs: Vec::new(),
        };
        for node in nodes.as_array()? {
            let style = Reader {
                calcs: &mut tree.calcs,
                style: node["s"].as_object()?,
            }
            .read();
            let children = node["c"].as_array().into_iter().flatten();
            tree.nodes.push(Node {
                style,
                measured: node["m"].as_bool().unwrap_or(false),
                children: children
                    .map(|child| child.as_u64().map(|child| child as usize))
                    .collect::<Option<_>>()?,
                parent: None,
                cache: Cache::new(),
                layout: Layout::with_order(0),
                hoisted: Vec::new(),
                grid: DetailedLayoutInfo::None,
            });
        }
        for index in 0..tree.nodes.len() {
            for child in tree.nodes[index].children.clone() {
                if child <= index || child >= tree.nodes.len() {
                    return None;
                }
                tree.nodes[child].parent = Some(index);
            }
        }
        Some(tree)
    }

    pub fn set_style(&mut self, index: usize, style: &Value) -> Option<()> {
        let style = Reader {
            calcs: &mut self.calcs,
            style: style.as_object()?,
        }
        .read();
        self.nodes.get_mut(index)?.style = style;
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

    pub fn compute(&mut self, root: usize, available: [Available; 2], measure: &mut Measure<'_>) {
        let space = available.map(|space| match space {
            Available::Definite(px) => AvailableSpace::Definite(px),
            Available::MinContent => AvailableSpace::MinContent,
            Available::MaxContent => AvailableSpace::MaxContent,
        });
        let size = Size {
            width: space[0],
            height: space[1],
        };
        let mut pass = Pass {
            tree: self,
            measure,
        };
        compute_root_layout(&mut pass, root.into(), size);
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
        let LayoutTree { nodes, calcs } = &mut *self.tree;
        let node = &nodes[usize::from(id)];
        let measure = &mut *self.measure;
        let mut baseline = None;
        let mut output = compute_leaf_layout(
            inputs,
            &node.style,
            |handle, basis| resolve(calcs, handle, basis),
            |known, available| {
                if !node.measured {
                    return Size {
                        width: known.width.unwrap_or(0.0),
                        height: known.height.unwrap_or(0.0),
                    };
                }
                let measured = measure(
                    usize::from(id),
                    [known.width, known.height],
                    [available.width.into(), available.height.into()],
                );
                baseline = measured.baseline;
                Size {
                    width: known.width.unwrap_or(measured.width),
                    height: known.height.unwrap_or(measured.height),
                }
            },
        );
        if let Some(baseline) = baseline {
            output.baselines = Baselines::from_first(Some(baseline));
        }
        output
    }
}

fn resolve(calcs: &[Expr], handle: CalcHandle, basis: f32) -> f32 {
    let index = (handle.to_bits() >> 3) as usize;
    let expr = index.checked_sub(1).and_then(|index| calcs.get(index));
    expr.map_or(0.0, |expr| expr.resolve(basis))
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
        resolve(&self.tree.calcs, handle, basis)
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
        self.node_mut(id).grid = DetailedLayoutInfo::Grid(Box::new(info));
    }
}
