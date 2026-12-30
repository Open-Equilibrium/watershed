use crate::MAX_GRID_LINES;
use crate::tree::Pass;
use taffy::prelude::*;
use taffy::tree::LayoutInput;
use taffy::{
    MaxTrackSizingFunction, MaybeResolve, MinTrackSizingFunction, RepetitionCount, ResolveOrZero,
};

const VISITS: usize = 4;

type Template = Vec<GridTemplateComponent<String>>;

fn repeats(template: &Template) -> Option<usize> {
    template.iter().position(|part| match part {
        GridTemplateComponent::Repeat(held) => !matches!(held.count, RepetitionCount::Count(_)),
        GridTemplateComponent::Single(_) => false,
    })
}

pub(crate) fn fixed(template: &[GridTemplateComponent<String>]) -> usize {
    let tracks = |part: &GridTemplateComponent<String>| match part {
        GridTemplateComponent::Repeat(held) => match held.count {
            RepetitionCount::Count(count) => usize::from(count) * held.tracks.len(),
            _ => 0,
        },
        GridTemplateComponent::Single(_) => 1,
    };
    template.iter().map(tracks).sum()
}

fn beyond(line: &Line<GridPlacement<String>>, tracks: usize) -> usize {
    use GridPlacement::{Line as At, NamedSpan, Span};
    let spanned = match (&line.start, &line.end) {
        (Span(span) | NamedSpan(_, span), _) | (_, Span(span) | NamedSpan(_, span)) => {
            usize::from(*span)
        }
        (At(start), At(end)) => {
            let (start, end) = (i32::from(start.as_i16()), i32::from(end.as_i16()));
            match (start < 0) == (end < 0) {
                true => start.abs_diff(end) as usize,
                false => tracks,
            }
        }
        _ => 1,
    };
    spanned.saturating_sub(1)
}

impl Pass<'_, '_, '_> {
    pub(crate) fn spanned(&self, id: NodeId) -> usize {
        let node = self.node(id);
        if node.style.display != Display::Grid {
            return 0;
        }
        let most = |template: &Template| match repeats(template) {
            Some(_) => MAX_GRID_LINES,
            None => fixed(template),
        };
        let across = most(&node.style.grid_template_columns);
        let down = most(&node.style.grid_template_rows);
        let kids = node.children.iter().map(|kid| &self.tree.nodes[*kid].style);
        let spans = kids.map(|kid| beyond(&kid.grid_column, across) + beyond(&kid.grid_row, down));
        spans.sum::<usize>() / VISITS
    }

    pub(crate) fn bounded(&mut self, id: NodeId, inputs: LayoutInput) -> Option<[Template; 2]> {
        let style = &self.node(id).style;
        let templates = [&style.grid_template_columns, &style.grid_template_rows];
        if templates.iter().all(|template| repeats(template).is_none()) {
            return None;
        }
        let calc = |handle, basis| self.tree.resolve(handle, basis);
        let parent = inputs.parent_size;
        let room = inputs
            .known_dimensions
            .or(style.size.maybe_resolve(parent, calc))
            .or(style.max_size.maybe_resolve(parent, calc))
            .or(style.min_size.maybe_resolve(parent, calc));
        let gap = style.gap.resolve_or_zero(room, calc);
        let rooms = [(room.width, gap.width), (room.height, gap.height)];
        let mut made = templates.map(Clone::clone);
        for (template, (room, gap)) in made.iter_mut().zip(rooms) {
            if let Some(room) = room {
                widened(template, room, gap, &calc);
            }
        }
        let style = &mut self.node_mut(id).style;
        let [columns, rows] = made;
        Some([
            std::mem::replace(&mut style.grid_template_columns, columns),
            std::mem::replace(&mut style.grid_template_rows, rows),
        ])
    }
}

fn widened(
    template: &mut Template,
    room: f32,
    gap: f32,
    calc: &impl Fn(taffy::CalcHandle, f32) -> f32,
) {
    let free = MAX_GRID_LINES.saturating_sub(fixed(template));
    let at = repeats(template).and_then(|at| template.get_mut(at));
    let Some(GridTemplateComponent::Repeat(held)) = at else {
        return;
    };
    let most = (free / held.tracks.len().max(1)).max(1) as f32;
    let least = room / most - gap * held.tracks.len() as f32;
    let size = |track: &TrackSizingFunction| {
        let most = track.max.definite_value(Some(room), calc);
        let least = track.min.definite_value(Some(room), calc).unwrap_or(0.0);
        most.unwrap_or(least).max(least)
    };
    let short = least - held.tracks.iter().map(size).sum::<f32>();
    let Some(first) = held.tracks.first_mut().filter(|_| short > 0.0) else {
        return;
    };
    let wide = LengthPercentage::length(size(first) + short);
    if first.max.definite_value(Some(room), calc).is_some() {
        first.max = MaxTrackSizingFunction::from(wide);
    }
    first.min = MinTrackSizingFunction::from(wide);
}
