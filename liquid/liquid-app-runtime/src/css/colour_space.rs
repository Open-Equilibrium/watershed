use super::colour::Shade;
use super::tokens::Token;
use super::value::UNWRITTEN;

type Three = [f64; 3];
type Matrix = [Three; 3];

const SRGB: Matrix = [
    [
        0.412_390_799_265_959,
        0.357_584_339_383_878,
        0.180_480_788_401_834,
    ],
    [
        0.212_639_005_871_510,
        0.715_168_678_767_756,
        0.072_192_315_360_734,
    ],
    [
        0.019_330_818_715_592,
        0.119_194_779_794_626,
        0.950_532_152_249_661,
    ],
];
const P3: Matrix = [
    [
        0.486_570_948_648_216,
        0.265_667_693_169_093,
        0.198_217_285_234_363,
    ],
    [
        0.228_974_564_069_749,
        0.691_738_521_836_506,
        0.079_286_914_093_745,
    ],
    [0.0, 0.045_113_381_858_903, 1.043_944_368_900_976],
];
const A98: Matrix = [
    [
        0.576_669_042_910_131,
        0.185_558_237_906_546,
        0.188_228_646_234_995,
    ],
    [
        0.297_344_975_250_536,
        0.627_363_566_255_466,
        0.075_291_458_493_998,
    ],
    [
        0.027_031_361_386_412,
        0.070_688_852_535_827,
        0.991_337_536_837_639,
    ],
];
const REC2020: Matrix = [
    [
        0.636_958_048_301_291,
        0.144_616_903_586_208,
        0.168_880_975_164_172,
    ],
    [
        0.262_700_212_011_267,
        0.677_998_071_518_871,
        0.059_301_716_469_862,
    ],
    [0.0, 0.028_072_693_049_087, 1.060_985_057_710_791],
];
const PROPHOTO: Matrix = [
    [
        0.797_766_644_900_642,
        0.135_181_297_400_533,
        0.031_347_734_128_392,
    ],
    [
        0.288_074_828_819_401,
        0.711_835_234_241_873,
        0.000_089_936_938_726,
    ],
    [0.0, 0.0, 0.825_104_602_510_460],
];
const TO_D50: Matrix = [
    [
        1.047_929_792_544_997,
        0.022_946_870_601_610,
        -0.050_192_266_289_205,
    ],
    [
        0.029_627_808_770_056,
        0.990_434_426_753_880,
        -0.017_073_799_063_419,
    ],
    [
        -0.009_243_040_646_205,
        0.015_055_191_490_298,
        0.751_874_281_428_137,
    ],
];
const WHITE: Three = [0.964_295_676_429_567_7, 1.0, 0.825_104_602_510_460_2];
const ACHROMATIC: f64 = 1e-4;

fn times(matrix: &Matrix, [x, y, z]: Three) -> Three {
    matrix.map(|[a, b, c]| a * x + b * y + c * z)
}

fn inverse([[a, b, c], [d, e, f], [g, h, i]]: &Matrix) -> Matrix {
    let (one, two, three) = (e * i - f * h, f * g - d * i, d * h - e * g);
    let whole = a * one + b * two + c * three;
    [
        [one, c * h - b * i, b * f - c * e],
        [two, a * i - c * g, c * d - a * f],
        [three, b * g - a * h, a * e - b * d],
    ]
    .map(|row| row.map(|value| value / whole))
}

fn signed(value: f64, curve: impl Fn(f64) -> f64) -> f64 {
    curve(value.abs()).copysign(value)
}

pub fn gamma(value: f64) -> f64 {
    signed(value, |value| match value <= 0.003_130_8 {
        true => value * 12.92,
        false => 1.055 * value.powf(1.0 / 2.4) - 0.055,
    })
}

pub fn linear(value: f64) -> f64 {
    signed(value, |value| match value <= 0.040_45 {
        true => value / 12.92,
        false => ((value + 0.055) / 1.055).powf(2.4),
    })
}

fn power(by: f64) -> impl Fn(f64) -> f64 {
    move |value| signed(value, |value| value.powf(by))
}

fn to_xyz(rgb: Three) -> Three {
    times(&SRGB, rgb.map(linear))
}

fn from_xyz(xyz: Three) -> Three {
    times(&inverse(&SRGB), xyz).map(gamma)
}

fn from_oklab([l, a, b]: Three) -> Three {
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

fn to_oklab(rgb: Three) -> Three {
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

fn from_lab([l, a, b]: Three) -> Three {
    let fy = (l + 16.0) / 116.0;
    let axis = |f: f64| match f * f * f > 216.0 / 24_389.0 {
        true => f * f * f,
        false => (116.0 * f - 16.0) * 27.0 / 24_389.0,
    };
    let shares = [axis(fy + a / 500.0), axis(fy), axis(fy - b / 200.0)];
    let d50 = [0, 1, 2].map(|index: usize| shares[index] * WHITE[index]);
    from_xyz(times(&inverse(&TO_D50), d50))
}

fn to_lab(rgb: Three) -> Three {
    let d50 = times(&TO_D50, to_xyz(rgb));
    let [x, y, z] = [0, 1, 2].map(|index: usize| {
        let share = d50[index] / WHITE[index];
        match share > 216.0 / 24_389.0 {
            true => share.cbrt(),
            false => (24_389.0 / 27.0 * share + 16.0) / 116.0,
        }
    });
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

fn polar([l, a, b]: Three) -> Three {
    [l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0)]
}

fn flat([l, chroma, hue]: Three) -> Three {
    let hue = hue.to_radians();
    [l, chroma * hue.cos(), chroma * hue.sin()]
}

fn from_hsl([hue, saturation, lightness]: Three) -> Three {
    let (saturation, lightness) = (saturation / 100.0, lightness / 100.0);
    let reach = saturation * lightness.min(1.0 - lightness);
    [0.0, 8.0, 4.0].map(|offset| {
        let k = (offset + hue / 30.0).rem_euclid(12.0);
        lightness - reach * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

fn to_hsl([r, g, b]: Three) -> Three {
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let (reach, lightness) = (most - least, (most + least) / 2.0);
    if reach < 1e-9 {
        return [0.0, 0.0, lightness * 100.0];
    }
    let hue = if most == r {
        (g - b) / reach
    } else if most == g {
        (b - r) / reach + 2.0
    } else {
        (r - g) / reach + 4.0
    };
    let room = lightness.min(1.0 - lightness);
    let saturation = match room.abs() < 1e-9 {
        true => 0.0,
        false => (most - lightness) / room,
    };
    [
        (hue * 60.0).rem_euclid(360.0),
        saturation * 100.0,
        lightness * 100.0,
    ]
}

fn from_hwb([hue, white, black]: Three) -> Three {
    let (white, black) = (white / 100.0, black / 100.0);
    let sum = (white + black).max(1.0);
    let pure = from_hsl([hue, 100.0, 50.0]);
    pure.map(|value| value * (1.0 - (white + black) / sum) + white / sum)
}

fn to_hwb(rgb: Three) -> Three {
    let [r, g, b] = rgb;
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    [to_hsl(rgb)[0], least * 100.0, (1.0 - most) * 100.0]
}

pub fn to_srgb(space: &str, values: Three) -> Option<Three> {
    Some(match space {
        "srgb" => values,
        "srgb-linear" => values.map(gamma),
        "display-p3" => from_xyz(times(&P3, values.map(linear))),
        "display-p3-linear" => from_xyz(times(&P3, values)),
        "a98-rgb" => from_xyz(times(&A98, values.map(power(563.0 / 256.0)))),
        "rec2020" => from_xyz(times(&REC2020, values.map(power(2.4)))),
        "prophoto-rgb" => {
            let light = values.map(|value| {
                signed(value, |value| match value < 16.0 / 512.0 {
                    true => value / 16.0,
                    false => value.powf(1.8),
                })
            });
            from_xyz(times(&inverse(&TO_D50), times(&PROPHOTO, light)))
        }
        "xyz" | "xyz-d65" => from_xyz(values),
        "xyz-d50" => from_xyz(times(&inverse(&TO_D50), values)),
        "lab" => from_lab(values),
        "lch" => from_lab(flat(values)),
        "oklab" => from_oklab(values),
        "oklch" => from_oklab(flat(values)),
        "hsl" => from_hsl(values),
        "hwb" => from_hwb(values),
        _ => return None,
    })
}

pub fn from_srgb(space: &str, rgb: Three) -> Option<Three> {
    let own = |matrix: &Matrix| times(&inverse(matrix), to_xyz(rgb));
    Some(match space {
        "srgb" => rgb,
        "srgb-linear" => rgb.map(linear),
        "display-p3" => own(&P3).map(gamma),
        "display-p3-linear" => own(&P3),
        "a98-rgb" => own(&A98).map(power(256.0 / 563.0)),
        "rec2020" => own(&REC2020).map(power(1.0 / 2.4)),
        "prophoto-rgb" => {
            let light = times(&inverse(&PROPHOTO), times(&TO_D50, to_xyz(rgb)));
            light.map(|value| {
                signed(value, |value| match value < 1.0 / 512.0 {
                    true => value * 16.0,
                    false => value.powf(1.0 / 1.8),
                })
            })
        }
        "xyz" | "xyz-d65" => to_xyz(rgb),
        "xyz-d50" => times(&TO_D50, to_xyz(rgb)),
        "lab" => to_lab(rgb),
        "lch" => polar(to_lab(rgb)),
        "oklab" => to_oklab(rgb),
        "oklch" => polar(to_oklab(rgb)),
        "hsl" => to_hsl(rgb),
        "hwb" => to_hwb(rgb),
        _ => return None,
    })
}

#[derive(Clone, Debug)]
pub struct Way {
    space: String,
    hue: String,
}

impl Way {
    pub fn new(space: &str) -> Self {
        Self {
            space: space.to_owned(),
            hue: "shorter".to_owned(),
        }
    }

    pub fn turns(&self) -> bool {
        matches!(self.space.as_str(), "oklch" | "lch" | "hsl" | "hwb")
    }

    pub fn is_srgb(&self) -> bool {
        self.space == "srgb"
    }

    pub fn read(words: &[&Token]) -> Result<(Self, usize), String> {
        let Some(Token::Ident(space)) = words.first() else {
            return Err(format!("in {UNWRITTEN}"));
        };
        let mut way = Self::new(&space.to_ascii_lowercase());
        if from_srgb(&way.space, [0.0; 3]).is_none() {
            return Err(format!("in {space} {UNWRITTEN}"));
        }
        let (Some(Token::Ident(how)), Some(Token::Ident(hue))) = (words.get(1), words.get(2))
        else {
            return Ok((way, 1));
        };
        if hue != "hue" || !way.turns() {
            return Ok((way, 1));
        }
        if !matches!(
            how.as_str(),
            "shorter" | "longer" | "increasing" | "decreasing"
        ) {
            return Err(format!("{how} hue {UNWRITTEN}"));
        }
        way.hue.clone_from(how);
        Ok((way, 3))
    }

    fn turn(&self, from: f64, into: f64) -> f64 {
        let apart = ((into - from) * 1e6).round() / 1e6;
        match self.hue.as_str() {
            "longer" if apart > 0.0 && apart < 180.0 => apart - 360.0,
            "longer" if apart > -180.0 && apart <= 0.0 => apart + 360.0,
            "increasing" if apart < 0.0 => apart + 360.0,
            "decreasing" if apart > 0.0 => apart - 360.0,
            "shorter" if apart > 180.0 => apart - 360.0,
            "shorter" if apart < -180.0 => apart + 360.0,
            _ => apart,
        }
    }

    fn own(&self, shade: &Shade) -> ([f64; 4], [bool; 4]) {
        let [r, g, b, alpha] = shade.rgba;
        let kept = self.space == shade.space
            && (!matches!(self.space.as_str(), "hsl" | "hwb") || shade.none.contains(&true));
        let [one, two, three] = match kept {
            true => shade.own,
            false => from_srgb(&self.space, [r, g, b]).unwrap_or([r, g, b]),
        };
        let (given, wanted) = (roles(&shade.space), roles(&self.space));
        let mut none = [false; 4];
        for (role, none) in wanted.into_iter().zip(&mut none) {
            *none = (0..3).any(|at| shade.none[at] && given[at] == role);
        }
        none[3] = shade.none[3];
        let plain = match self.space.as_str() {
            "oklch" => two < ACHROMATIC,
            "lch" | "hsl" => two < ACHROMATIC * 100.0,
            "hwb" => two + three > 100.0 - ACHROMATIC * 100.0,
            _ => false,
        };
        if let Some(hue) = self.hue_at().filter(|_| plain && !kept) {
            none[hue] = true;
        }
        ([one, two, three, alpha], none)
    }

    fn hue_at(&self) -> Option<usize> {
        roles(&self.space).iter().position(|role| *role == 'h')
    }

    pub fn blend(&self, a: &Shade, b: &Shade, share: f64) -> [f64; 4] {
        let ((mut from, no_from), (mut into, no_into)) = (self.own(a), self.own(b));
        for at in 0..4 {
            match (no_from[at], no_into[at]) {
                (true, false) => from[at] = into[at],
                (false, true) => into[at] = from[at],
                _ => {}
            }
        }
        let hue = self.hue_at();
        if let Some(hue) = hue {
            into[hue] = from[hue] + self.turn(from[hue], into[hue]);
        }
        let alpha = from[3] + (into[3] - from[3]) * share;
        let mixed = [0, 1, 2].map(|index: usize| match hue == Some(index) || alpha == 0.0 {
            true => from[index] + (into[index] - from[index]) * share,
            false => {
                (from[index] * from[3] * (1.0 - share) + into[index] * into[3] * share) / alpha
            }
        });
        let [r, g, b] = to_srgb(&self.space, mixed).unwrap_or(mixed);
        [r, g, b, alpha]
    }
}

fn roles(space: &str) -> [char; 3] {
    match space {
        "lab" | "oklab" => ['l', 'a', 'b'],
        "lch" | "oklch" => ['l', 'c', 'h'],
        "hsl" => ['h', 'c', 'l'],
        "hwb" => ['h', 'w', 'k'],
        _ => ['x', 'y', 'z'],
    }
}
