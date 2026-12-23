use crate::flex::flows;
use crate::tree::Pass;
use crate::units::cut;
use taffy::prelude::*;
use taffy::tree::{LayoutInput, LayoutOutput, RequestedAxis, RunMode, SizingMode};
use taffy::{BlockContext, CalcHandle, MaybeResolve, Overflow, ResolveOrZero};

const DEFINITE: Size<bool> = Size {
    width: true,
    height: true,
};

type Heights = (
    Dimension,
    LengthPercentageAuto,
    LengthPercentageAuto,
    Dimension,
);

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
        let crosses = self.node(id).crosses;
        let ask = |pass: &mut Self, known, room: Size<AvailableSpace>, axis| {
            let inputs = LayoutInput {
                known_dimensions: known,
                available_space: room,
                run_mode: RunMode::ComputeSize,
                axis,
                ..inputs
            };
            pass.inside(id, inputs, None).size
        };
        let along = |width| Size {
            width,
            height: match crosses {
                true => AvailableSpace::MinContent,
                false => inputs.available_space.height,
            },
        };
        let mut frozen = Vec::new();
        if known.width.is_none() {
            let width = if let Some(height) = known.height {
                let content = if widens {
                    let least = Size {
                        width: AvailableSpace::MinContent,
                        ..inputs.available_space
                    };
                    let known = if crosses { known } else { Size::NONE };
                    ask(self, known, least, RequestedAxis::Horizontal).width
                } else {
                    0.0
                };
                wide(height).max(content)
            } else {
                let room = inputs.available_space;
                let content = ask(self, Size::NONE, room, RequestedAxis::Horizontal).width;
                let (least, most) = (least.height.map(wide), most.height.map(wide));
                hold(content, least, most, 0.0)
            };
            known.width = Some(across(width));
        }
        if let (Some(width), None) = (known.width, known.height) {
            let width = across(width);
            let shape = down(tall(width));
            let grid = self.node(id).style.display == Display::Grid;
            let content = if heightens {
                if !grid && !crosses {
                    frozen = self.freeze(id, (shape - edges.height).max(0.0));
                }
                let room = along(AvailableSpace::Definite(width));
                let content = match frozen.is_empty() {
                    true => ask(self, known, room, RequestedAxis::Both).height,
                    false => self.grown(id, inputs, width),
                };
                let size = Size {
                    width,
                    height: shape,
                };
                let filled = (grid && content > shape).then(|| self.within(id, inputs, size));
                let filled = filled.flatten().map(|filled| filled + edges.height);
                filled.unwrap_or(content)
            } else {
                0.0
            };
            known.height = Some(down(shape.max(content)));
        }
        let inputs = LayoutInput {
            known_dimensions: known,
            known_dimensions_are_definite: DEFINITE,
            ..inputs
        };
        let output = self.inside(id, inputs, block);
        for (kid, heights) in frozen {
            for (style, heights) in self.tree.nodes[kid].views().into_iter().zip(heights) {
                set(style, heights);
            }
        }
        output
    }

    fn grown(&mut self, id: NodeId, inputs: LayoutInput, width: f32) -> f32 {
        let inputs = LayoutInput {
            known_dimensions: Size {
                width: Some(width),
                height: None,
            },
            available_space: Size {
                width: AvailableSpace::Definite(width),
                ..inputs.available_space
            },
            run_mode: RunMode::ComputeSize,
            axis: RequestedAxis::Both,
            ..inputs
        };
        self.fresh(id, inputs, None).size.height
    }

    fn within(&mut self, id: NodeId, mut inputs: LayoutInput, size: Size<f32>) -> Option<f32> {
        inputs.known_dimensions = size.map(Some);
        inputs.known_dimensions_are_definite = DEFINITE;
        self.rows_within(id, inputs)
    }

    fn freeze(&mut self, id: NodeId, height: f32) -> Vec<(usize, Vec<Heights>)> {
        let down = self.lies_down(id);
        let mut held = Vec::new();
        for kid in self.node(id).children.clone() {
            let style = &self.tree.nodes[kid].style;
            if style.display == Display::None || !flows(style) {
                continue;
            }
            let mut views = self.tree.nodes[kid].views();
            let own: Vec<_> = views.iter().map(|style| heights(style)).collect();
            drop(views);
            let calc = |handle, basis| self.tree.resolve(handle, basis);
            let fixed: Vec<_> = own
                .iter()
                .map(|own| resolved(*own, down, height, calc))
                .collect();
            if fixed == own {
                continue;
            }
            views = self.tree.nodes[kid].views();
            views
                .into_iter()
                .zip(fixed)
                .for_each(|(style, heights)| set(style, heights));
            held.push((kid, own));
        }
        held
    }
}

fn heights(style: &Style) -> Heights {
    (
        style.size.height,
        style.min_size.height,
        style.max_size.height,
        style.flex_basis,
    )
}

fn set(style: &mut Style, heights: Heights) {
    style.size.height = heights.0;
    style.min_size.height = heights.1;
    style.max_size.height = heights.2;
    style.flex_basis = heights.3;
}

fn resolved(
    (size, least, most, basis): Heights,
    down: bool,
    height: f32,
    calc: impl Fn(CalcHandle, f32) -> f32 + Copy,
) -> Heights {
    let first = basis.maybe_resolve(Some(height), calc).filter(|_| down);
    let limit = |length| share(length, height, calc).map_or(length, LengthPercentageAuto::length);
    (
        share(size, height, calc).map_or(size, |px| Dimension::length(first.unwrap_or(px))),
        limit(least),
        limit(most),
        first.map_or(basis, Dimension::length),
    )
}

fn share<T: MaybeResolve<Option<f32>, Option<f32>> + Copy>(
    length: T,
    height: f32,
    calc: impl Fn(CalcHandle, f32) -> f32 + Copy,
) -> Option<f32> {
    match length.maybe_resolve(None, calc) {
        None => length.maybe_resolve(Some(height), calc),
        Some(_) => None,
    }
}
