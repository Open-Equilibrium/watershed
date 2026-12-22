use super::faces::{Face, Wish};

const RAISE: f64 = 0.15;

const FAMILIES: &[(&str, [f64; 7])] = &[
    (
        "system-ui",
        [0.6299, 0.5264, 0.967, 0.211, 0.0, 0.058, 0.705],
    ),
    ("sans-serif", [0.556, 0.523, 0.77, 0.23, 0.0, 0.049, 0.717]),
    ("serif", [0.5, 0.449, 0.75, 0.25, 0.0, 0.049, 0.662]),
    ("monospace", [0.6, 0.451, 0.754, 0.246, 0.0, 0.057, 0.587]),
    ("cursive", [0.516, 0.467, 1.118, 0.465, 0.0, 0.049, 0.788]),
    ("fantasy", [0.663, 0.445, 0.94, 0.603, 0.0, 0.067, 0.67]),
    ("helvetica", [0.556, 0.523, 0.77, 0.23, 0.0, 0.049, 0.717]),
    ("times", [0.5, 0.449, 0.75, 0.25, 0.0, 0.049, 0.662]),
    ("courier", [0.6, 0.451, 0.754, 0.246, 0.0, 0.057, 0.587]),
    ("arial", [0.556, 0.519, 0.905, 0.212, 0.033, 0.073, 0.716]),
    (
        "helvetica neue",
        [0.556, 0.517, 0.952, 0.213, 0.028, 0.05, 0.714],
    ),
    (
        "times new roman",
        [0.5, 0.447, 0.891, 0.216, 0.042, 0.048, 0.662],
    ),
    ("georgia", [0.614, 0.481, 0.917, 0.219, 0.0, 0.049, 0.693]),
    ("verdana", [0.636, 0.545, 1.005, 0.21, 0.0, 0.058, 0.727]),
    ("tahoma", [0.546, 0.545, 1.0, 0.207, 0.0, 0.063, 0.727]),
    (
        "trebuchet ms",
        [0.524, 0.523, 0.939, 0.222, 0.0, 0.062, 0.722],
    ),
    ("courier new", [0.6, 0.423, 0.833, 0.3, 0.0, 0.041, 0.571]),
    ("menlo", [0.602, 0.547, 0.928, 0.236, 0.0, 0.043, 0.729]),
    ("monaco", [0.6, 0.545, 1.0, 0.25, 0.083, 0.075, 0.758]),
    ("palatino", [0.5, 0.471, 0.823, 0.277, 0.0, 0.058, 0.695]),
    ("avenir", [0.556, 0.468, 1.0, 0.366, 0.0, 0.05, 0.708]),
    ("avenir next", [0.58, 0.468, 1.0, 0.366, 0.0, 0.05, 0.708]),
    ("futura", [0.617, 0.476, 1.039, 0.26, 0.03, 0.078, 0.761]),
    ("gill sans", [0.5, 0.449, 0.918, 0.23, 0.0, 0.049, 0.687]),
    ("optima", [0.556, 0.473, 0.919, 0.268, 0.025, 0.05, 0.691]),
    ("baskerville", [0.5, 0.4, 0.898, 0.246, 0.0, 0.049, 0.669]),
    ("didot", [0.556, 0.429, 0.941, 0.299, 0.024, 0.05, 0.721]),
    ("impact", [0.536, 0.648, 1.009, 0.211, 0.0, 0.049, 0.799]),
    ("arial black", [0.667, 0.519, 1.101, 0.31, 0.0, 0.06, 0.722]),
    (
        "comic sans ms",
        [0.61, 0.54, 1.102, 0.292, 0.0, 0.085, 0.749],
    ),
    (
        "lucida grande",
        [0.632, 0.53, 0.967, 0.211, 0.0, 0.048, 0.723],
    ),
    ("charter", [0.556, 0.481, 0.98, 0.24, 0.0, 0.061, 0.679]),
    (
        "hoefler text",
        [0.596, 0.425, 0.721, 0.279, 0.0, 0.049, 0.69],
    ),
    (
        "american typewriter",
        [0.637, 0.5, 0.904, 0.25, 0.0, 0.049, 0.671],
    ),
    ("andale mono", [0.6, 0.509, 0.907, 0.218, 0.0, 0.049, 0.695]),
    (
        "arial narrow",
        [0.456, 0.519, 0.936, 0.212, 0.0, 0.049, 0.722],
    ),
    (
        "copperplate",
        [0.611, 0.44, 0.763, 0.248, 0.019, 0.049, 0.55],
    ),
    (
        "marker felt",
        [0.57, 0.575, 0.868, 0.218, 0.0, 0.049, 0.832],
    ),
    (
        "chalkboard",
        [0.569, 0.502, 0.98, 0.283, 0.013, 0.049, 0.69],
    ),
    (
        "noteworthy",
        [0.694, 0.534, 1.28, 0.32, 0.015, 0.049, 0.868],
    ),
    (
        "snell roundhand",
        [0.5, 0.36, 0.937, 0.324, 0.0, 0.049, 0.722],
    ),
    (
        "brush script mt",
        [0.438, 0.37, 0.889, 0.338, 0.0, 0.049, 0.64],
    ),
    (
        "bradley hand",
        [0.545, 0.434, 0.85, 0.399, 0.0, 0.049, 0.543],
    ),
    (
        "big caslon",
        [0.533, 0.473, 0.934, 0.257, 0.018, 0.049, 0.725],
    ),
    ("bodoni 72", [0.533, 0.437, 0.936, 0.266, 0.0, 0.049, 0.702]),
    ("cochin", [0.5, 0.372, 0.897, 0.25, 0.0, 0.049, 0.658]),
    ("rockwell", [0.587, 0.513, 0.679, 0.321, 0.2, 0.049, 0.736]),
    (
        "iowan old style",
        [0.556, 0.479, 1.036, 0.329, 0.0, 0.049, 0.705],
    ),
    ("seravek", [0.592, 0.48, 0.925, 0.302, 0.0, 0.049, 0.666]),
    (
        "superclarendon",
        [0.705, 0.509, 0.98, 0.225, 0.056, 0.049, 0.743],
    ),
    ("phosphate", [0.578, 0.667, 0.94, 0.26, 0.05, 0.049, 0.667]),
];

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

pub fn face(family: &str) -> Option<Face> {
    let name = match family {
        "BlinkMacSystemFont" => "system-ui".to_owned(),
        family => family.to_ascii_lowercase(),
    };
    let (_, [zero, ex, ascent, descent, gap, underline, cap]) =
        *FAMILIES.iter().find(|(known, _)| *known == name)?;
    Some(Face {
        zero,
        ex,
        cap,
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
    FAMILIES.iter().skip(6).find_map(|(family, _)| {
        let rest = [&given, &shorter].into_iter().find_map(|given| {
            let rest = given.strip_prefix(&plain(family))?;
            STYLES.iter().find(|(style, ..)| *style == rest)
        });
        rest.map(|(_, weight, italic)| (*family, *weight, *italic))
    })
}
