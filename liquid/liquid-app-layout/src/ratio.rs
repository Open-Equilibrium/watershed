use crate::flex::flows;
use crate::tree::Pass;
use crate::units::cut;
use taffy::prelude::*;
use taffy::tree::{LayoutInput, LayoutOutput, RequestedAxis, RunMode, SizingMode};
use taffy::{BlockContext, MaybeResolve, Overflow, ResolveOrZero};

const DEFINITE: Size<bool> = Size {
    width: true,
    height: true,
};

impl Pass<'_, '_, '_> {
    pub(crate) fn shaped(
        &mut self,
        id: NodeId,
        inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
        ratio: f32,
    ) -> LayoutOutput {
        let style = &self.node(id).style;
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let parent = inputs.parent_size;
        let edges = style.padding.resolve_or_zero(parent.width, calc)
            + style.border.resolve_or_zero(parent.width, calc);
        let edges = edges.sum_axes();
        let extra = match style.box_sizing {
            BoxSizing::BorderBox => Size::ZERO,
            BoxSizing::ContentBox => edges,
        };
        let styled = inputs.sizing_mode == SizingMode::InherentSize;
        let resolve = |size: Size<Option<f32>>| Size {
            width: size.width.filter(|_| styled).map(|px| px + extra.width),
            height: size.height.filter(|_| styled).map(|px| px + extra.height),
        };
        let least = resolve(style.min_size.maybe_resolve(parent, calc));
        let most = resolve(style.max_size.maybe_resolve(parent, calc));
        let hold = |px: f32, least: Option<f32>, most: Option<f32>, edge: f32| {
            px.min(most.unwrap_or(f32::INFINITY))
                .max(least.unwrap_or(0.0))
                .max(edge)
        };
        let across = |px: f32| hold(px, least.width, most.width, edges.width);
        let down = |px: f32| hold(px, least.height, most.height, edges.height);
        let wide = |height: f32| cut((height - extra.height) * ratio) + extra.width;
        let tall = |width: f32| cut((width - extra.width) / ratio) + extra.height;
        let size = resolve(style.size.maybe_resolve(parent, calc));
        let grows = |least: Option<f32>, overflow: Overflow| {
            least.is_none() && matches!(overflow, Overflow::Visible | Overflow::Clip)
        };
        let widens = grows(least.width, style.overflow.x);
        let heightens = grows(least.height, style.overflow.y);
        let mut known = Size {
            width: inputs.known_dimensions.width.or(size.width.map(across)),
            height: inputs.known_dimensions.height.or(size.height.map(down)),
        };
        let ask = |pass: &mut Self, known, width, axis| {
            let inputs = LayoutInput {
                known_dimensions: known,
                available_space: Size {
                    width,
                    ..inputs.available_space
                },
                run_mode: RunMode::ComputeSize,
                axis,
                ..inputs
            };
            pass.inside(id, inputs, None).size
        };
        let mut grown = None;
        if known.width.is_none() {
            let width = if let Some(height) = known.height {
                let content = if widens {
                    let least = AvailableSpace::MinContent;
                    ask(self, Size::NONE, least, RequestedAxis::Horizontal).width
                } else {
                    0.0
                };
                wide(height).max(content)
            } else {
                let room = inputs.available_space.width;
                let content = ask(self, Size::NONE, room, RequestedAxis::Horizontal).width;
                let (least, most) = (least.height.map(wide), most.height.map(wide));
                hold(content, least, most, 0.0)
            };
            known.width = Some(across(width));
        }
        if let (Some(width), None) = (known.width, known.height) {
            let width = across(width);
            let content = if heightens {
                let room = AvailableSpace::Definite(width);
                let content = ask(self, known, room, RequestedAxis::Both).height;
                let filled = self
                    .held_within(
                        id,
                        inputs,
                        Size {
                            width,
                            height: down(tall(width)),
                        },
                        content,
                    )
                    .map(|filled| filled + edges.height);
                let flat = self.node(id).style.display == Display::Block;
                grown = filled.filter(|filled| flat && *filled > down(tall(width)));
                filled.unwrap_or(content)
            } else {
                0.0
            };
            let height = down(tall(width).max(content));
            known.height = Some(grown.map_or(height, |_| down(tall(width))));
            grown = grown.map(|_| height);
        }
        let inputs = LayoutInput {
            known_dimensions: known,
            known_dimensions_are_definite: DEFINITE,
            ..inputs
        };
        let mut output = self.inside(id, inputs, block);
        output.size.height = grown.unwrap_or(output.size.height);
        output
    }

    fn held_within(
        &mut self,
        id: NodeId,
        mut inputs: LayoutInput,
        size: Size<f32>,
        content: f32,
    ) -> Option<f32> {
        inputs.known_dimensions = size.map(Some);
        inputs.known_dimensions_are_definite = DEFINITE;
        let display = self.node(id).style.display;
        if display == Display::Grid {
            return (content > size.height)
                .then(|| self.rows_within(id, inputs))
                .flatten();
        }
        let flowing = |kid: &usize| {
            let style = &self.tree.nodes[*kid].style;
            style.display != Display::None && flows(style)
        };
        let kids: Vec<usize> = self.node(id).children.clone();
        let kids: Vec<usize> = kids.into_iter().filter(flowing).collect();
        let shares = |kid: &usize| {
            let height = self.tree.nodes[*kid].style.size.height;
            !height.is_auto() && height.maybe_resolve(None, |_, _| 0.0).is_none()
        };
        if !kids.iter().any(shares) {
            return None;
        }
        inputs.run_mode = RunMode::PerformLayout;
        inputs.axis = RequestedAxis::Both;
        self.fresh(id, inputs, None);
        let outer = |kid: &usize| {
            let layout = &self.tree.nodes[*kid].layout;
            let margin = layout.margin.top + layout.margin.bottom;
            (
                layout.location.y - layout.margin.top,
                layout.size.height + margin,
            )
        };
        let boxes = kids.iter().map(outer);
        let way = self.node(id).style.flex_direction;
        let row = display == Display::Flex
            && matches!(way, FlexDirection::Row | FlexDirection::RowReverse);
        if row {
            return boxes.map(|(_, height)| height).reduce(f32::max);
        }
        let ends = boxes.map(|(top, height)| (top, top + height));
        let (top, end) = ends.reduce(|one, other| (one.0.min(other.0), one.1.max(other.1)))?;
        Some(end - top)
    }
}
