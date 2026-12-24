use crate::parts;
use crate::subgrid::Probe;
use crate::tree::{Node, Pass};
use std::collections::HashMap;
use taffy::prelude::*;
use taffy::tree::{LayoutInput, LayoutOutput, RunMode};
use taffy::{Direction, compute_flexbox_layout};

const NEAR: f32 = 1.5 / 64.0;

#[derive(Default)]
pub(crate) struct Held {
    down: bool,
    sizes: HashMap<usize, f32>,
}

impl Held {
    pub(crate) fn hold(&self, id: NodeId, mut known: Size<Option<f32>>) -> Size<Option<f32>> {
        if let Some(size) = self.sizes.get(&usize::from(id)) {
            let side = match self.down {
                true => &mut known.height,
                false => &mut known.width,
            };
            *side = side.map(|px| if (px - size).abs() < NEAR { *size } else { px });
        }
        known
    }
}

pub(crate) fn flows(style: &Style) -> bool {
    !matches!(style.position, Position::Absolute | Position::Fixed)
}

fn along(size: Size<f32>, down: bool) -> f32 {
    if down { size.height } else { size.width }
}

impl Pass<'_, '_, '_> {
    pub(crate) fn lies_down(&self, id: NodeId) -> bool {
        let direction = self.node(id).style.flex_direction;
        matches!(
            direction,
            FlexDirection::Column | FlexDirection::ColumnReverse
        )
    }

    fn lines(&self, id: NodeId, kids: Vec<(usize, f32)>) -> Vec<Vec<usize>> {
        let rtl = self.node(id).style.direction == Direction::Rtl && !self.lies_down(id);
        let mut lines: Vec<Vec<usize>> = Vec::new();
        let mut last = f32::INFINITY;
        for (kid, at) in kids {
            let at = if rtl { -at } else { at };
            if at < last && (last - at) > NEAR {
                lines.push(Vec::new());
            }
            last = at;
            lines
                .iter_mut()
                .last()
                .into_iter()
                .for_each(|line| line.push(kid));
        }
        lines
    }

    pub(crate) fn flexible(&mut self, id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        if inputs.run_mode != RunMode::PerformLayout {
            let inputs = self.unstretched(id, inputs);
            return compute_flexbox_layout(self, id, inputs);
        }
        let flexes = |kid: &&usize| {
            let style = &self.tree.nodes[**kid].style;
            (style.flex_grow > 0.0 || style.flex_shrink > 0.0) && flows(style)
        };
        let many = self.node(id).children.iter().filter(flexes).count() > 1;
        let own = match many {
            true => self.divided(id, inputs),
            false => Held::default(),
        };
        let around = std::mem::replace(&mut self.held, own);
        let output = compute_flexbox_layout(self, id, inputs);
        self.held = around;
        self.spaced(id);
        output
    }

    fn unstretched(&self, id: NodeId, mut inputs: LayoutInput) -> LayoutInput {
        let node = self.node(id);
        let wraps = node.style.flex_wrap != FlexWrap::NoWrap && !self.lies_down(id);
        let mut kids = node.children.iter().map(|kid| &self.tree.nodes[*kid]);
        if wraps && inputs.known_dimensions.width.is_none() && kids.any(Node::keeps) {
            inputs.known_dimensions.height = None;
            inputs.available_space.height = AvailableSpace::MaxContent;
        }
        inputs
    }

    fn divided(&mut self, id: NodeId, inputs: LayoutInput) -> Held {
        let down = self.lies_down(id);
        self.steps += self.node(id).children.len();
        let around = self.probe.replace(Probe::default());
        let _ = compute_flexbox_layout(self, id, inputs);
        let Some(probe) = std::mem::replace(&mut self.probe, around) else {
            return Held::default();
        };
        let asked: HashMap<usize, f32> = probe
            .known
            .iter()
            .filter_map(|(kid, known)| Some((*kid, if down { known.height } else { known.width }?)))
            .collect();
        let mut held = Held {
            down,
            ..Held::default()
        };
        if asked.values().all(|size| parts::whole(*size)) {
            return held;
        }
        let place = |kid: usize| {
            let layout = probe.places.get(&kid)?;
            Some((
                kid,
                if down {
                    layout.location.y
                } else {
                    layout.location.x
                },
            ))
        };
        let kids = probe.known.iter().filter_map(|(kid, _)| place(*kid));
        for mut line in self.lines(id, kids.collect()) {
            line.sort_unstable();
            let sizes: Vec<f32> = line
                .iter()
                .map(|kid| asked.get(kid).copied().unwrap_or(0.0))
                .collect();
            let style = |kid: &usize| &self.tree.nodes[*kid].style;
            let grows = line
                .iter()
                .zip(&sizes)
                .all(|(kid, size)| parts::whole(*size) || style(kid).flex_grow > 0.0);
            let weigh = |(kid, size): (&usize, &f32)| match grows {
                true => style(kid).flex_grow,
                false => {
                    let edges = probe.places.get(kid).map(|laid| laid.padding + laid.border);
                    let edges = edges.map_or(0.0, |edges| along(edges.sum_axes(), down));
                    style(kid).flex_shrink * (size - edges).max(0.0)
                }
            };
            let weights: Vec<f32> = line.iter().zip(&sizes).map(weigh).collect();
            held.sizes
                .extend(line.into_iter().zip(parts::flexed(&sizes, &weights, grows)));
        }
        held
    }

    pub(crate) fn spreads(&self, id: NodeId) -> bool {
        use JustifyContent as Along;
        let style = &self.node(id).style;
        let spreads = [
            Along::SPACE_BETWEEN,
            Along::SPACE_AROUND,
            Along::SPACE_EVENLY,
        ];
        style.display == Display::Flex && spreads.contains(&style.justify_content)
    }

    fn spaced(&mut self, id: NodeId) {
        if !self.spreads(id) {
            return;
        }
        let down = self.lies_down(id);
        let place = |pass: &Self, kid: usize| {
            let at = pass.tree.nodes[kid].layout.location;
            if down { at.y } else { at.x }
        };
        let kids = self.node(id).children.iter().copied();
        let kids = kids.filter(|kid| flows(&self.tree.nodes[*kid].style));
        let mut kids: Vec<_> = kids.map(|kid| (kid, place(self, kid))).collect();
        let direction = self.node(id).style.flex_direction;
        if matches!(
            direction,
            FlexDirection::RowReverse | FlexDirection::ColumnReverse
        ) {
            kids.reverse();
        }
        for line in self.lines(id, kids) {
            let first = place(self, line[0]);
            for kid in line {
                let at = parts::placed(first, place(self, kid));
                let spot = &mut self.tree.nodes[kid].layout.location;
                if down { spot.y = at } else { spot.x = at }
            }
        }
    }
}
