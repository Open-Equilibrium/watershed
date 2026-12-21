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

struct Font<'b>(&'b [u8]);

impl Font<'_> {
    fn u16(&self, at: usize) -> Option<usize> {
        let bytes = self.0.get(at..at.checked_add(2)?)?;
        Some(usize::from(u16::from_be_bytes([bytes[0], bytes[1]])))
    }

    fn i16(&self, at: usize) -> Option<f64> {
        Some(f64::from(self.u16(at)? as u16 as i16))
    }

    fn u32(&self, at: usize) -> Option<usize> {
        Some((self.u16(at)? << 16) | self.u16(at + 2)?)
    }

    fn table(&self, tag: &[u8]) -> Option<usize> {
        let records = (0..self.u16(4)?).map(|index| 12 + 16 * index);
        let mut found = records.filter(|at| self.0.get(*at..*at + 4) == Some(tag));
        self.u32(found.next()? + 8)
    }

    fn glyph(&self, char: usize) -> Option<usize> {
        let cmap = self.table(b"cmap")?;
        (0..self.u16(cmap + 2)?).find_map(|index| {
            let at = cmap.checked_add(self.u32(cmap + 8 + 8 * index)?)?;
            match self.u16(at)? {
                4 => self.segment(at, char),
                12 => (0..self.u32(at + 12)?.min(0xffff)).find_map(|group| {
                    let at = at + 16 + 12 * group;
                    let (first, last) = (self.u32(at)?, self.u32(at + 4)?);
                    let within = (first..=last).contains(&char);
                    within.then(|| Some(self.u32(at + 8)? + char - first))?
                }),
                _ => None,
            }
        })
    }

    fn segment(&self, at: usize, char: usize) -> Option<usize> {
        let size = self.u16(at + 6)?;
        let (ends, starts) = (at + 14, at + 16 + size);
        let segment = (0..size / 2).find(|index| self.u16(ends + 2 * index) >= Some(char))?;
        let start = self.u16(starts + 2 * segment)?;
        if start > char {
            return None;
        }
        let delta = self.u16(starts + size + 2 * segment)?;
        let place = starts + 2 * size + 2 * segment;
        let glyph = match self.u16(place)? {
            0 => char,
            offset => self.u16(place + offset + 2 * (char - start))?,
        };
        Some((glyph + delta) & 0xffff).filter(|glyph| *glyph != 0)
    }

    fn face(&self) -> Option<Face> {
        let (head, wide) = (self.table(b"head")?, self.table(b"hhea")?);
        let units = self.u16(head + 18).filter(|units| *units > 0)? as f64;
        let share = |units_high: f64| (units_high / units).clamp(0.0, 10.0);
        let count = self.u16(wide + 34)?.checked_sub(1)?;
        let widths = self.table(b"hmtx")?;
        let zero = self.glyph(usize::from(b'0'));
        let zero = zero.and_then(|glyph| self.i16(widths + 4 * glyph.min(count)));
        let shape = self.table(b"OS/2");
        let ex = shape
            .filter(|at| self.u16(*at) >= Some(2))
            .and_then(|at| self.i16(at + 86))
            .filter(|height| *height > 0.0)
            .or_else(|| self.top(usize::from(b'x')));
        let line = self.table(b"post").and_then(|at| self.i16(at + 10));
        let height = self.i16(wide + 4)? - self.i16(wide + 6)? + self.i16(wide + 8)?.max(0.0);
        Some(Face {
            zero: zero.map_or(UNKNOWN.zero, share),
            ex: ex.map_or(UNKNOWN.ex, share),
            height: share(height),
            underline: line.map_or(UNKNOWN.underline, share),
        })
    }

    fn top(&self, char: usize) -> Option<f64> {
        let glyph = self.glyph(char)?;
        let (places, shapes) = (self.table(b"loca")?, self.table(b"glyf")?);
        let place = match self.u16(self.table(b"head")? + 50)? {
            0 => 2 * self.u16(places + 2 * glyph)?,
            _ => self.u32(places + 4 * glyph)?,
        };
        self.i16(shapes.checked_add(place)? + 8)
    }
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
        if let Some(face) = Font(bytes).face() {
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
