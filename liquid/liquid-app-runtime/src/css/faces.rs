use crate::font::unpack;
use read_fonts::{FontRef, TableProvider};
use serde_json::Value as Json;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub zero: f64,
    pub ex: f64,
    pub height: f64,
    pub underline: f64,
}

const UNKNOWN: Face = Face {
    zero: 0.5,
    ex: 0.449,
    height: 1.15,
    underline: 0.049,
};

const INSTALLED: &[(&str, [f64; 4])] = &[
    ("system-ui", [0.606, 0.508, 1.178, 0.058]),
    ("blinkmacsystemfont", [0.606, 0.508, 1.178, 0.058]),
    ("sans-serif", [0.556, 0.523, 1.15, 0.049]),
    ("serif", [0.5, 0.449, 1.15, 0.049]),
    ("monospace", [0.6, 0.451, 1.15, 0.057]),
    ("cursive", [0.516, 0.467, 1.583, 0.049]),
    ("fantasy", [0.663, 0.445, 1.543, 0.067]),
    ("helvetica", [0.556, 0.523, 1.15, 0.049]),
    ("times", [0.5, 0.449, 1.15, 0.049]),
    ("courier", [0.6, 0.451, 1.15, 0.057]),
    ("arial", [0.556, 0.519, 1.15, 0.073]),
    ("helvetica neue", [0.556, 0.517, 1.193, 0.05]),
    ("times new roman", [0.5, 0.447, 1.149, 0.048]),
    ("georgia", [0.614, 0.481, 1.136, 0.049]),
    ("verdana", [0.636, 0.545, 1.215, 0.058]),
    ("tahoma", [0.546, 0.545, 1.207, 0.063]),
    ("trebuchet ms", [0.524, 0.523, 1.161, 0.062]),
    ("courier new", [0.6, 0.423, 1.133, 0.041]),
    ("menlo", [0.602, 0.547, 1.164, 0.043]),
    ("monaco", [0.6, 0.545, 1.333, 0.075]),
    ("palatino", [0.5, 0.471, 1.1, 0.058]),
    ("avenir", [0.556, 0.468, 1.366, 0.05]),
    ("avenir next", [0.58, 0.468, 1.366, 0.05]),
    ("futura", [0.617, 0.476, 1.329, 0.078]),
    ("gill sans", [0.5, 0.449, 1.148, 0.049]),
    ("optima", [0.556, 0.473, 1.212, 0.05]),
    ("baskerville", [0.5, 0.4, 1.144, 0.049]),
    ("didot", [0.556, 0.429, 1.264, 0.05]),
    ("impact", [0.536, 0.648, 1.22, 0.049]),
    ("arial black", [0.667, 0.519, 1.411, 0.06]),
    ("comic sans ms", [0.61, 0.54, 1.394, 0.085]),
    ("lucida grande", [0.632, 0.53, 1.178, 0.048]),
    ("charter", [0.556, 0.481, 1.22, 0.061]),
];

impl Default for Face {
    fn default() -> Self {
        UNKNOWN
    }
}

fn measured(bytes: &[u8]) -> Option<Face> {
    let bytes = unpack::sfnt(bytes).ok()?;
    let font = FontRef::new(&bytes).ok()?;
    let units = f64::from(font.head().ok()?.units_per_em());
    let share = |high: f64| (high / units).clamp(0.0, 10.0);
    let glyph = |letter: char| font.cmap().ok()?.map_codepoint(letter);
    let zero = glyph('0').and_then(|zero| font.hmtx().ok()?.advance(zero));
    let written = font.os2().ok().and_then(|shape| shape.sx_height());
    let drawn = || {
        let shape = font
            .loca(None)
            .ok()?
            .get_glyf(glyph('x')?, &font.glyf().ok()?);
        Some(shape.ok()??.y_max())
    };
    let ex = written.filter(|high| *high > 0).or_else(drawn);
    let line = font.post().ok().map(|post| post.underline_thickness());
    let lines = font.hhea().ok()?;
    let [up, down, gap] = [lines.ascender(), lines.descender(), lines.line_gap()]
        .map(|part| f64::from(part.to_i16()));
    (units > 0.0).then(|| Face {
        zero: zero.map_or(UNKNOWN.zero, |wide| share(wide.into())),
        ex: ex.map_or(UNKNOWN.ex, |high| share(high.into())),
        height: share(up - down + gap.max(0.0)),
        underline: line.map_or(UNKNOWN.underline, |high| share(high.to_i16().into())),
    })
}

#[derive(Debug, Default)]
pub struct Faces(Vec<(String, f64, Face)>);

impl Faces {
    pub fn learn(&mut self, font: &Json, bytes: &[u8]) {
        let family = font["family"].as_str().unwrap_or_default();
        let weight = match font["weight"].as_str().unwrap_or("normal") {
            "bold" => 700.0,
            text => text
                .split(' ')
                .next()
                .and_then(|first| first.parse().ok())
                .unwrap_or(400.0),
        };
        if let Some(face) = measured(bytes) {
            self.0.push((family.to_owned(), weight, face));
        }
    }

    pub fn find(&self, families: Option<&Json>, weight: f64) -> Face {
        let families = families.and_then(Json::as_array).into_iter().flatten();
        let mut found = families.filter_map(Json::as_str).filter_map(|family| {
            let own = self.0.iter().filter(|(name, ..)| name == family);
            let far = |held: &&(String, f64, Face)| (held.1 - weight).abs();
            let own = own.min_by(|one, other| far(one).total_cmp(&far(other)));
            let family = family.to_ascii_lowercase();
            own.map(|(.., face)| *face).or_else(|| {
                let (_, [zero, ex, height, underline]) =
                    *INSTALLED.iter().find(|(name, _)| *name == family)?;
                Some(Face {
                    zero,
                    ex,
                    height,
                    underline,
                })
            })
        });
        found.next().unwrap_or(UNKNOWN)
    }
}
