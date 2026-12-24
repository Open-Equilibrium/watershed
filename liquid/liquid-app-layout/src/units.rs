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

pub fn shared(px: f32, part: f32, whole: f32) -> f32 {
    let made = f64::from(px) * f64::from(part) / f64::from(whole);
    if px.abs() < WHOLE {
        ((made * f64::from(UNITS)).trunc() / f64::from(UNITS)) as f32
    } else {
        made as f32
    }
}

pub fn raised(px: f32) -> f32 {
    kept(px, |units| (units - SLACK).ceil())
}
