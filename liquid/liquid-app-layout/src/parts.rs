use crate::units::{UNITS, WHOLE, cut, nearest};

const SLACK: f64 = 2e-3;
const SAME: f32 = 1e-4;

pub fn whole(px: f32) -> bool {
    (px - nearest(px)).abs() * UNITS <= SAME * px.abs().max(100.0)
}

fn units(px: f32) -> f64 {
    f64::from(px) * f64::from(UNITS)
}

fn px(units: f64) -> f32 {
    (units / f64::from(UNITS)) as f32
}

fn bounded(sizes: &[f32]) -> bool {
    sizes.iter().all(|size| size.abs() < WHOLE)
}

pub fn flexed(sizes: &[f32], weights: &[f32], grows: bool) -> Vec<f32> {
    let mut parts: Vec<f32> = sizes.iter().copied().map(nearest).collect();
    if !bounded(sizes) {
        return parts;
    }
    let open = |at: &usize| weights[*at] > 0.0 && !whole(sizes[*at]);
    let open: Vec<usize> = (0..sizes.len()).filter(open).collect();
    let left: Vec<f64> = (open.iter())
        .scan(0.0, |sum, at| {
            *sum += f64::from(weights[*at]);
            Some(*sum)
        })
        .collect();
    let mut rest = 0.0;
    for (at, left) in open.into_iter().zip(left).rev() {
        let weight = f64::from(weights[at]);
        let wanted = units(sizes[at]) + rest * weight / left;
        let part = match grows {
            true => (wanted + 0.5 + SLACK).floor(),
            false => (wanted - 0.5 - SLACK).ceil(),
        };
        rest += units(sizes[at]) - part;
        parts[at] = px(part);
    }
    parts
}

pub fn placed(first: f32, at: f32) -> f32 {
    cut(first) + nearest(at - first)
}

pub fn tracks(sizes: &[f32], shares: &[f32]) -> Vec<f32> {
    let mut parts: Vec<f32> = sizes.iter().copied().map(nearest).collect();
    if !bounded(sizes) {
        return parts;
    }
    let share = |at: usize| (shares[at] > 0.0).then(|| sizes[at] / shares[at]);
    let least = (0..sizes.len()).filter_map(share).fold(f32::MAX, f32::min);
    let flexes = |at: &usize| share(*at).is_some_and(|size| size <= least * (1.0 + SAME));
    let (open, held): (Vec<usize>, Vec<usize>) = (0..sizes.len()).partition(flexes);
    if open.iter().any(|at| !whole(sizes[*at])) {
        let room: f32 = open.iter().map(|at| sizes[*at]).sum();
        let sum: f32 = open.iter().map(|at| shares[*at]).sum();
        let one = f64::from(units(nearest(room)) as f32 / sum);
        let mut rest = 0.0;
        for at in open {
            let wanted = one * f64::from(shares[at]) + rest;
            let part = (wanted + f64::from(f32::EPSILON)).floor();
            rest = (wanted - part).max(0.0);
            parts[at] = px(part);
        }
    }
    let mut held: Vec<usize> = held.into_iter().filter(|at| !whole(sizes[*at])).collect();
    let room: f64 = held.iter().map(|at| units(sizes[*at])).sum();
    let low: f64 = held.iter().map(|at| units(sizes[*at]).floor()).sum();
    let spare = ((room - low).round() as usize).min(held.len());
    let late = held.split_off(held.len() - spare);
    for (at, extra) in held
        .into_iter()
        .map(|at| (at, 0.0))
        .chain(late.into_iter().map(|at| (at, 1.0)))
    {
        parts[at] = px(units(sizes[at]).floor() + extra);
    }
    parts
}

pub fn columns(sizes: &mut [f32], weights: &[f32], extra: f32) {
    let sum: f64 = weights.iter().map(|weight| f64::from(*weight)).sum();
    let last = weights.iter().rposition(|weight| *weight > 0.0);
    let mut rest = nearest(extra);
    for (at, (size, weight)) in sizes.iter_mut().zip(weights).enumerate() {
        let part = match Some(at) == last {
            true => rest,
            false => cut((f64::from(extra) * f64::from(*weight) / sum) as f32),
        };
        *size += part;
        rest -= part;
    }
}
