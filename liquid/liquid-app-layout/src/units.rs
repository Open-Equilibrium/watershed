pub const UNITS: f32 = 64.0;
pub const WHOLE: f32 = 131_072.0;
const SLACK: f32 = 1e-2;

fn kept(px: f32, round: impl FnOnce(f32) -> f32) -> f32 {
    if px.abs() < WHOLE {
        round(px * UNITS) / UNITS
    } else {
        px
    }
}

pub fn nearest(px: f32) -> f32 {
    kept(px, f32::round)
}

pub fn cut(px: f32) -> f32 {
    kept(px, |units| (units + SLACK.copysign(units)).trunc())
}

pub fn raised(px: f32) -> f32 {
    kept(px, |units| (units - SLACK).ceil())
}
