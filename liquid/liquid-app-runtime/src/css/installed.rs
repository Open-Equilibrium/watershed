use super::faces::{Face, Wish};
use std::collections::BTreeMap;
use std::sync::LazyLock;

const RAISE: f64 = 0.15;

const TABLE: &str = include_str!("installed.txt");

struct Family {
    lines: [f64; 4],
    letters: [Vec<(f64, [f64; 3])>; 2],
}

fn numbers<const N: usize>(text: &str) -> [f64; N] {
    let mut found = text.split(' ').map(|number| number.parse().unwrap_or(0.0));
    [0; N].map(|_| found.next().unwrap_or(0.0))
}

fn steps(text: &str) -> Vec<(f64, [f64; 3])> {
    let step = |step: &str| {
        let [from, zero, ex, cap] = numbers(step);
        (from, [zero, ex, cap])
    };
    text.split(',').map(step).collect()
}

static FAMILIES: LazyLock<BTreeMap<&str, Family>> = LazyLock::new(|| {
    let family = |line: &'static str| {
        let mut parts = line.split('|');
        let (name, lines) = (parts.next()?, numbers(parts.next()?));
        let plain = steps(parts.next()?);
        let leaning = parts.next().map_or_else(|| plain.clone(), steps);
        let letters = [plain, leaning];
        Some((name, Family { lines, letters }))
    };
    TABLE.lines().filter_map(family).collect()
});

const OPTICAL: [(f64, f64); 7] = [
    (17.0, 0.0),
    (18.0, 0.046),
    (20.0, 0.238),
    (22.0, 0.527),
    (24.0, 0.817),
    (26.0, 0.908),
    (28.0, 1.0),
];

fn between(low: f64, high: f64, share: f64) -> f64 {
    low + (high - low) * share.clamp(0.0, 1.0)
}

pub fn system(face: Face, Wish { weight, lean, .. }: Wish, size: f64) -> Face {
    let mut large = 1.0;
    for [(from, low), (to, high)] in OPTICAL.array_windows() {
        if size < *to {
            large = between(*low, *high, (size - from) / (to - from));
            break;
        }
    }
    let heavy = |[thin, plain, black]: [f64; 3]| match weight < 400.0 {
        true => between(thin, plain, (weight - 1.0) / 399.0),
        false => between(plain, black, (weight - 400.0) / 600.0),
    };
    let drawn = |small, big| between(heavy(small), heavy(big), large);
    let (zero, ex) = match lean == 0.0 {
        true => (
            drawn([0.6172, 0.6299, 0.7393], [0.5742, 0.6064, 0.7051]),
            drawn([0.5254, 0.5264, 0.5488], [0.5078, 0.5078, 0.5391]),
        ),
        false => (
            drawn([0.6172, 0.6299, 0.7383], [0.5879, 0.6274, 0.709]),
            drawn([0.5254, 0.5264, 0.5499], [0.5078, 0.5078, 0.5406]),
        ),
    };
    Face { zero, ex, ..face }
}

const GENERIC: [&str; 6] = [
    "system-ui",
    "sans-serif",
    "serif",
    "monospace",
    "cursive",
    "fantasy",
];

const RAISED: [&str; 6] = [
    "sans-serif",
    "serif",
    "monospace",
    "helvetica",
    "times",
    "courier",
];

const STYLES: [(&str, u32, bool); 6] = [
    ("", 400, false),
    ("regular", 400, false),
    ("bold", 700, false),
    ("italic", 400, true),
    ("bolditalic", 700, true),
    ("light", 300, false),
];

pub fn face(family: &str, weight: f64, leaning: bool) -> Option<Face> {
    let name = match family {
        "BlinkMacSystemFont" => "system-ui".to_owned(),
        family => family.to_ascii_lowercase(),
    };
    let family = FAMILIES.get(name.as_str())?;
    let [ascent, descent, gap, underline] = family.lines;
    let drawn = match weight > 400.0 {
        true => (weight / 100.0).ceil() * 100.0,
        false => (weight / 100.0).floor() * 100.0,
    };
    let steps = &family.letters[usize::from(leaning)];
    let step = steps.iter().rfind(|(from, _)| *from <= drawn);
    let (_, [zero, ex, cap]) = step.or(steps.first())?;
    Some(Face {
        zero: *zero,
        ex: *ex,
        cap: *cap,
        wide: 1.0,
        ascent,
        descent,
        gap,
        underline,
        optical: name == "system-ui",
        raise: if RAISED.contains(&name.as_str()) {
            RAISE
        } else {
            0.0
        },
    })
}

fn plain(name: &str) -> String {
    let letters = name.chars().filter(char::is_ascii_alphanumeric);
    letters.collect::<String>().to_ascii_lowercase()
}

pub fn local(name: &str) -> Option<(&'static str, u32, bool)> {
    let given = plain(name);
    let shorter = given.replace("mt", "").replace("ps", "");
    let named = FAMILIES.keys().filter(|family| !GENERIC.contains(family));
    named.into_iter().find_map(|family| {
        let rest = [&given, &shorter].into_iter().find_map(|given| {
            let rest = given.strip_prefix(&plain(family))?;
            STYLES.iter().find(|(style, ..)| *style == rest)
        });
        rest.map(|(_, weight, italic)| (*family, *weight, *italic))
    })
}
