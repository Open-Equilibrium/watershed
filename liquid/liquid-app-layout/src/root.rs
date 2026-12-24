use crate::tree::Pass;
use taffy::prelude::*;
use taffy::tree::{LayoutInput, RequestedAxis, RunMode, SizingMode};
use taffy::{MaybeResolve, ResolveOrZero, compute_root_layout};

impl Pass<'_, '_, '_> {
    pub(crate) fn spread(&mut self, room: Size<AvailableSpace>) {
        let root = NodeId::from(0_usize);
        let style = self.node(root).style.clone();
        let own = style.aspect_ratio.is_some() || self.node(root).natural.is_some();
        let fills = style.size.width.is_auto() && !own;
        if let (true, Some(wide)) = (fills, room.width.into_option()) {
            let calc = |handle, basis| self.tree.resolve(handle, basis);
            let parent = Some(wide);
            let padding = style.padding.resolve_or_zero(parent, calc);
            let border = style.border.resolve_or_zero(parent, calc);
            let margin = style.margin.resolve_or_zero(parent, calc);
            let edge = match style.box_sizing {
                BoxSizing::BorderBox => 0.0,
                BoxSizing::ContentBox => (padding + border).horizontal_axis_sum(),
            };
            let inner = (wide - margin.horizontal_axis_sum() - edge).max(0.0);
            self.node_mut(root).style.size.width = Dimension::length(inner);
        }
        compute_root_layout(self, root, room);
        self.node_mut(root).style = style;
    }

    pub(crate) fn fitted(&mut self, room: Size<AvailableSpace>) {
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
}
