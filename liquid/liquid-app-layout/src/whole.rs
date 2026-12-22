use crate::parts;
use crate::subgrid::{ACROSS, DOWN, widths};
use crate::tree::Pass;
use taffy::prelude::*;
use taffy::tree::{LayoutInput, LayoutOutput, RequestedAxis, RunMode};
use taffy::{
    DetailedGridTracksInfo, DetailedLayoutInfo, RepetitionCount, TrackSizingFunction,
    compute_grid_layout,
};

type Tracks = DetailedGridTracksInfo<String>;

fn listed(template: &[GridTemplateComponent<String>], many: usize) -> Vec<TrackSizingFunction> {
    let tracks = |part: &GridTemplateComponent<String>| match part {
        GridTemplateComponent::Single(_) => 1,
        GridTemplateComponent::Repeat(held) => match held.count {
            RepetitionCount::Count(count) => usize::from(count) * held.tracks.len(),
            _ => 0,
        },
    };
    let fixed: usize = template.iter().map(tracks).sum();
    let mut found = Vec::new();
    for part in template {
        match part {
            GridTemplateComponent::Single(track) => found.push(*track),
            GridTemplateComponent::Repeat(held) => {
                let count = match held.count {
                    RepetitionCount::Count(count) => usize::from(count),
                    _ => many.saturating_sub(fixed) / held.tracks.len().max(1),
                };
                found.extend((0..count).flat_map(|_| held.tracks.iter().copied()));
            }
        }
    }
    found
}

fn loose(template: &[GridTemplateComponent<String>], autos: &[TrackSizingFunction]) -> bool {
    let open = |track: &TrackSizingFunction| track.max.is_fr() || track.max.is_intrinsic();
    let many = |part: &GridTemplateComponent<String>| match part {
        GridTemplateComponent::Single(track) => usize::from(open(track)),
        GridTemplateComponent::Repeat(held) => 2 * usize::from(held.tracks.iter().any(open)),
    };
    template.iter().map(many).sum::<usize>() > 1 || autos.iter().any(open)
}

fn share(track: &TrackSizingFunction) -> f32 {
    match track.max.is_fr() {
        true => track.max.into_raw().value(),
        false => 0.0,
    }
}

fn counts_back(line: &Line<GridPlacement<String>>) -> bool {
    let back =
        |side: &GridPlacement<String>| matches!(side, GridPlacement::Line(at) if at.as_i16() < 0);
    back(&line.start) || back(&line.end)
}

impl Pass<'_, '_, '_> {
    fn fills(&self, id: NodeId, inputs: LayoutInput) -> bool {
        let style = &self.node(id).style;
        let tall = inputs.known_dimensions.height.is_some() || !style.size.height.is_auto();
        let many = style.grid_template_rows.is_empty() && self.node(id).children.len() > 1;
        tall && (many || loose(&style.grid_template_rows, &style.grid_auto_rows))
    }

    fn whole(&self, id: NodeId, axis: usize, tracks: &Tracks) -> Option<Tracks> {
        let found = widths(tracks);
        if found.iter().all(|size| parts::whole(*size)) || tracks.negative_implicit_tracks > 0 {
            return None;
        }
        let kept = tracks
            .collapsed_tracks
            .first()
            .map_or(found.len(), |gone| gone.start);
        let gone: usize = tracks.collapsed_tracks.iter().map(|gone| gone.len()).sum();
        if kept + gone < found.len() {
            return None;
        }
        let style = &self.node(id).style;
        let column = matches!(
            style.grid_auto_flow,
            GridAutoFlow::Column | GridAutoFlow::ColumnDense
        );
        let explicit = usize::from(tracks.explicit_tracks);
        let (template, autos) = match axis {
            ACROSS => (&style.grid_template_columns, &style.grid_auto_columns),
            _ => (&style.grid_template_rows, &style.grid_auto_rows),
        };
        if explicit != found.len() || gone > 0 {
            let back = |kid: &usize| {
                let own = &self.tree.nodes[*kid].style;
                counts_back(if axis == ACROSS {
                    &own.grid_column
                } else {
                    &own.grid_row
                })
            };
            let flows = column == (axis == ACROSS);
            if (!flows && gone == 0) || self.node(id).children.iter().any(back) {
                return None;
            }
        }
        let mut shares: Vec<f32> = listed(template, explicit).iter().map(share).collect();
        shares.resize(explicit, 0.0);
        let autos = autos.iter().map(share).collect::<Vec<_>>();
        let auto = |at: usize| autos.get(at % autos.len().max(1)).copied().unwrap_or(0.0);
        shares.extend((0..found.len() - explicit).map(auto));
        let mut at = 0.0;
        let place = |size: f32| {
            let start = at;
            at += size;
            Line { start, end: at }
        };
        let positions = parts::tracks(&found[..kept], &shares[..kept]);
        Some(Tracks {
            positions: positions.into_iter().map(place).collect(),
            ..tracks.clone()
        })
    }

    pub(crate) fn gridded(&mut self, id: NodeId, inputs: LayoutInput) -> LayoutOutput {
        self.bare(id);
        let fills = self.fills(id, inputs);
        let style = &self.node(id).style;
        let spread = fills || loose(&style.grid_template_columns, &style.grid_auto_columns);
        let measured = inputs.known_dimensions.width.is_some()
            && inputs.axis != RequestedAxis::Horizontal
            && inputs.run_mode == RunMode::ComputeSize;
        if !(measured || inputs.run_mode == RunMode::PerformLayout) || !spread {
            return compute_grid_layout(self, id, inputs);
        }
        let kids = self.node(id).children.clone();
        let info = self.probe(id, inputs, kids, false).map(|found| found.info);
        self.bare(id);
        let Some(mut info) = info else {
            return LayoutOutput::HIDDEN;
        };
        let mut columns = self.whole(id, ACROSS, &info.columns);
        let mut rows = self.whole(id, DOWN, &info.rows).filter(|_| fills);
        if columns.is_none() && rows.is_some() && self.any_turns(id) {
            let plain = info.columns.negative_implicit_tracks == 0;
            match plain && info.columns.collapsed_tracks.is_empty() {
                true => columns = Some(info.columns.clone()),
                false => rows = None,
            }
        }
        if columns.is_none() && rows.is_none() {
            return compute_grid_layout(self, id, inputs);
        }
        if columns.is_some() {
            for kid in &self.node(id).children {
                self.tree.nodes[*kid].sized.set(true);
            }
        }
        let held = Box::new(self.node(id).style.clone());
        for (axis, tracks) in [(ACROSS, columns), (DOWN, rows)] {
            if let Some(tracks) = tracks {
                self.fix(id, axis, &tracks);
            }
        }
        let output = compute_grid_layout(self, id, inputs);
        let node = self.node_mut(id);
        node.style = *held;
        if let DetailedLayoutInfo::Grid(found) = &node.grid {
            for (own, new) in [
                (&mut info.columns.positions, &found.columns.positions),
                (&mut info.rows.positions, &found.rows.positions),
            ] {
                let end = new.last().map_or(0.0, |last| last.end);
                own.fill(Line { start: end, end });
                own.iter_mut().zip(new).for_each(|(own, new)| *own = *new);
            }
            node.grid = DetailedLayoutInfo::Grid(Box::new(info));
        }
        output
    }

    pub(crate) fn bare(&mut self, id: NodeId) {
        for at in 0..self.node(id).children.len() {
            let kid = self.node(id).children[at];
            self.tree.nodes[kid].guise = None;
            self.tree.nodes[kid].sized.set(false);
        }
    }
}
