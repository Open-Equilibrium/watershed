use crate::length::Calcs;
use crate::seen::{self, Seen};
use crate::style::taken;
use crate::tree::Pass;
use serde_json::{Map, Value};
use taffy::prelude::*;
use taffy::tree::{LayoutInput, RequestedAxis, RunMode, SizingMode};
use taffy::{CalcHandle, ResolveOrZero};

#[derive(Clone, Copy, Debug)]
enum Content {
    Least,
    Most,
    Fit(CalcHandle),
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    least: Option<Content>,
    most: Option<Content>,
}

fn content(given: &Map<String, Value>, calcs: &mut Calcs, name: &str) -> Option<Content> {
    match given.get(name)?.as_str()? {
        "min-content" => Some(Content::Least),
        "max-content" => Some(Content::Most),
        "fit-content" => Some(Content::Fit(calcs.fit(&taken(given, ["left", "right"])))),
        _ => None,
    }
}

impl Limits {
    pub fn read(given: &Map<String, Value>, calcs: &mut Calcs) -> Option<Self> {
        let limits = Self {
            least: content(given, calcs, "min-width"),
            most: content(given, calcs, "max-width"),
        };
        (limits.least.is_some() || limits.most.is_some()).then_some(limits)
    }

    pub fn free(self, style: &mut Style) {
        if self.least.is_some() {
            style.min_size.width = LengthPercentageAuto::auto();
        }
        if self.most.is_some() {
            style.max_size.width = LengthPercentageAuto::auto();
        }
    }

    pub fn wants(self) -> [bool; 2] {
        let asks =
            |wanted: fn(&Content) -> bool| [self.least, self.most].iter().flatten().any(wanted);
        [
            asks(|content| !matches!(content, Content::Most)),
            asks(|content| !matches!(content, Content::Least)),
        ]
    }

    pub fn hold(
        self,
        style: &mut Style,
        seen: Option<&mut Seen>,
        calcs: &mut Calcs,
        [narrow, wide]: [f32; 2],
    ) {
        let mut length = |content| match content {
            Content::Least => LengthPercentageAuto::length(narrow),
            Content::Most => LengthPercentageAuto::length(wide),
            Content::Fit(handle) => {
                calcs.fitted(handle, [narrow, wide]);
                LengthPercentageAuto::calc(handle)
            }
        };
        let (least, most) = (self.least.map(&mut length), self.most.map(&mut length));
        let views = seen.map(|seen| {
            let Seen {
                block,
                flex,
                grid,
                loose,
                sizing,
            } = seen;
            let views = [block, flex, grid, loose];
            views.into_iter().chain(sizing)
        });
        for view in std::iter::once(style).chain(views.into_iter().flatten()) {
            view.min_size.width = least.unwrap_or(view.min_size.width);
            view.max_size.width = most.unwrap_or(view.max_size.width);
        }
    }
}

impl Pass<'_, '_, '_> {
    pub(crate) fn limit(&mut self) {
        for index in (0..self.tree.nodes.len()).rev() {
            let node = &mut self.tree.nodes[index];
            let Some(limits) = node.limits.filter(|_| node.unlimited) else {
                continue;
            };
            node.unlimited = false;
            limits.free(&mut node.style);
            let spaces = [AvailableSpace::MinContent, AvailableSpace::MaxContent];
            let wants = limits.wants();
            let found = [0, 1].map(|at| match wants[at] {
                true => self.content_width(index.into(), spaces[at]),
                false => 0.0,
            });
            let node = &mut self.tree.nodes[index];
            let seen = node.seen.as_deref_mut();
            limits.hold(&mut node.style, seen, &mut node.calcs, found);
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
}
