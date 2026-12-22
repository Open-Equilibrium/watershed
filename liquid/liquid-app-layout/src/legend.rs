use crate::tree::Pass;
use taffy::prelude::*;
use taffy::tree::{LayoutInput, LayoutOutput, RequestedAxis, RunMode, SizingMode};
use taffy::{BlockContext, Direction, LayoutPartialTree, MaybeResolve, Point, ResolveOrZero};

struct Placed {
    size: Size<f32>,
    margin: Rect<Option<f32>>,
}

impl Placed {
    fn outer(&self) -> Size<f32> {
        let margin = self.margin.map(|side| side.unwrap_or(0.0));
        self.size + margin.sum_axes()
    }
}

impl Pass<'_, '_, '_> {
    fn legend(&mut self, legend: NodeId, room: Option<f32>, space: AvailableSpace) -> Placed {
        let parent_size = Size {
            width: room,
            height: None,
        };
        let style = self.node(legend).style.clone();
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let margin = style.margin.map(|side| side.maybe_resolve(room, calc));
        let away = margin.left.unwrap_or(0.0) + margin.right.unwrap_or(0.0);
        let inputs = LayoutInput {
            parent_size,
            available_space: Size {
                width: space.map_definite_value(|width| (width - away).max(0.0)),
                height: AvailableSpace::MaxContent,
            },
            known_dimensions: Size::NONE,
            known_dimensions_are_definite: Size {
                width: true,
                height: true,
            },
            sizing_mode: SizingMode::InherentSize,
            axis: RequestedAxis::Both,
            run_mode: RunMode::ComputeSize,
            vertical_margins_are_collapsible: Line::FALSE,
        };
        if style.size.width.is_auto() {
            self.node_mut(legend).style.size.width = Dimension::fit_content();
        }
        let size = self.compute_child_layout(legend, inputs).size;
        self.node_mut(legend).style = style;
        let known_dimensions = Size {
            width: Some(size.width),
            height: None,
        };
        let inputs = LayoutInput {
            known_dimensions,
            run_mode: RunMode::PerformLayout,
            ..inputs
        };
        let size = self.compute_child_layout(legend, inputs).size;
        Placed { size, margin }
    }

    pub fn framed(
        &mut self,
        id: NodeId,
        mut inputs: LayoutInput,
        block: Option<&mut BlockContext<'_>>,
        at: usize,
    ) -> LayoutOutput {
        let index = usize::from(id);
        let children = self.tree.nodes[index].children.clone();
        let legend = NodeId::from(children[at]);
        let parent = inputs.parent_size.width;
        let style = self.node(id).style.clone();
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let border = style.border.resolve_or_zero(parent, calc);
        let padding = style.padding.resolve_or_zero(parent, calc);
        let edges = (border + padding).horizontal_axis_sum();
        let room = self.inner_room(id, inputs);
        let space = room.map_or(inputs.available_space.width, AvailableSpace::Definite);
        let placed = self.legend(legend, room, space);
        let tall = placed.outer().height;
        let inset = ((placed.size.height - border.top) / 2.0).max(0.0);
        let node = self.node_mut(id);
        node.inset = [inset, 0.0];
        node.style.border.top = LengthPercentage::length(border.top.max(tall));
        node.children.remove(at);
        if inputs.known_dimensions.width.is_none() && inputs.run_mode == RunMode::PerformLayout {
            let sized = style.size.width.maybe_resolve(parent, |_, _| 0.0);
            let asked = LayoutInput {
                run_mode: RunMode::ComputeSize,
                ..inputs
            };
            let wide = self.boxed(id, asked, None).size.width;
            let least = placed.outer().width + edges;
            inputs.known_dimensions.width = sized.is_none().then_some(wide.max(least));
        }
        let mut output = self.boxed(id, inputs, block);
        let open = style.size.width.is_auto()
            || style.size.width.maybe_resolve(parent, |_, _| 0.0).is_none();
        if inputs.known_dimensions.width.is_none() && open {
            let least = placed.outer().width + edges;
            output.size.width = output.size.width.max(least);
        }
        let node = self.node_mut(id);
        node.style = style;
        node.children = children;
        if inputs.run_mode == RunMode::PerformLayout {
            let back = self.node(id).style.direction == Direction::Rtl;
            let inner = output.size.width - edges;
            let spare = (inner - placed.outer().width).max(0.0);
            let left = match (placed.margin.left, placed.margin.right) {
                (None, None) => spare / 2.0,
                (None, Some(_)) => spare,
                (Some(left), Some(_)) if back => left + spare,
                (Some(left), _) => left,
            };
            let down = ((border.top - tall) / 2.0).max(0.0) + placed.margin.top.unwrap_or(0.0);
            let layout = &mut self.node_mut(legend).layout;
            layout.size = placed.size;
            layout.location = Point {
                x: border.left + padding.left + left,
                y: down,
            };
        }
        output
    }
}
