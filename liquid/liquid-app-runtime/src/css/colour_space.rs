use super::colour::Rgba;

pub fn blend(space: &str, a: Rgba, b: Rgba, share: f64) -> Result<Rgba, String> {
    let to = |colour: Rgba| -> Result<[f64; 3], String> {
        let rgb = [colour[0], colour[1], colour[2]];
        Ok(match space {
            "srgb" => rgb,
            "srgb-linear" => rgb.map(linear),
            "oklab" | "lab" => to_oklab(rgb),
            "oklch" | "lch" | "hsl" => {
                let [l, x, y] = to_oklab(rgb);
                [l, x.hypot(y), y.atan2(x)]
            }
            other => {
                return Err(format!(
                    "colours cannot be mixed in {other}; use srgb, oklab or oklch"
                ));
            }
        })
    };
    let (mut from, mut into) = (to(a)?, to(b)?);
    let polar = matches!(space, "oklch" | "lch" | "hsl");
    if polar {
        if from[1] < 1e-4 {
            from[2] = into[2];
        }
        if into[1] < 1e-4 {
            into[2] = from[2];
        }
        let turn = std::f64::consts::TAU;
        let apart = (into[2] - from[2] + turn * 1.5).rem_euclid(turn) - turn / 2.0;
        into[2] = from[2] + apart;
    }
    let alpha = a[3] + (b[3] - a[3]) * share;
    let mut mixed = [0.0; 3];
    for index in 0..3 {
        mixed[index] = if (polar && index == 2) || alpha == 0.0 {
            from[index] + (into[index] - from[index]) * share
        } else {
            (from[index] * a[3] * (1.0 - share) + into[index] * b[3] * share) / alpha
        };
    }
    let rgb = match space {
        "srgb" => mixed,
        "srgb-linear" => mixed.map(gamma),
        _ if polar => from_oklab([
            mixed[0],
            mixed[1] * mixed[2].cos(),
            mixed[1] * mixed[2].sin(),
        ]),
        _ => from_oklab(mixed),
    };
    Ok([rgb[0], rgb[1], rgb[2], alpha])
}

pub fn from_hsl(hue: f64, saturation: f64, lightness: f64) -> [f64; 3] {
    let reach = saturation * lightness.min(1.0 - lightness);
    [0.0, 8.0, 4.0].map(|offset| {
        let k = (offset + hue / 30.0).rem_euclid(12.0);
        lightness - reach * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

pub fn gamma(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

pub fn linear(value: f64) -> f64 {
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

pub fn from_oklab([l, a, b]: [f64; 3]) -> [f64; 3] {
    let cube = |value: f64| value * value * value;
    let long = cube(l + 0.396_337_777_4 * a + 0.215_803_757_3 * b);
    let middle = cube(l - 0.105_561_345_8 * a - 0.063_854_172_8 * b);
    let short = cube(l - 0.089_484_177_5 * a - 1.291_485_548_0 * b);
    [
        gamma(4.076_741_662_1 * long - 3.307_711_591_3 * middle + 0.230_969_929_2 * short),
        gamma(-1.268_438_004_6 * long + 2.609_757_401_1 * middle - 0.341_319_396_5 * short),
        gamma(-0.004_196_086_3 * long - 0.703_418_614_7 * middle + 1.707_614_701_0 * short),
    ]
}

fn to_oklab(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(linear);
    let long = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_994_5 * b).cbrt();
    let middle = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let short = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * long + 0.793_617_785_0 * middle - 0.004_072_046_8 * short,
        1.977_998_495_1 * long - 2.428_592_205_0 * middle + 0.450_593_709_9 * short,
        0.025_904_037_1 * long + 0.782_771_766_2 * middle - 0.808_675_766_0 * short,
    ]
}

pub fn from_lab([l, a, b]: [f64; 3]) -> [f64; 3] {
    let fy = (l + 16.0) / 116.0;
    let axis = |f: f64| {
        if f * f * f > 216.0 / 24_389.0 {
            f * f * f
        } else {
            (116.0 * f - 16.0) * 27.0 / 24_389.0
        }
    };
    let (x, y, z) = (
        axis(fy + a / 500.0) * 0.964_22,
        axis(fy),
        axis(fy - b / 200.0) * 0.825_21,
    );
    [
        gamma(3.133_856_1 * x - 1.616_866_7 * y - 0.490_614_6 * z),
        gamma(-0.978_768_4 * x + 1.916_141_5 * y + 0.033_454_0 * z),
        gamma(0.071_945_3 * x - 0.228_991_4 * y + 1.405_242_7 * z),
    ]
}
