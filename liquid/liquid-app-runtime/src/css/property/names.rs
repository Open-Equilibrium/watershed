use std::collections::HashMap;
use std::sync::LazyLock;

pub const MOST_FLEX: f64 = 1e24;
pub const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

pub const PERCENT: u8 = 1;
pub const NEGATIVE: u8 = 2;

pub struct Row {
    pub name: &'static str,
    pub flags: &'static str,
    pub kind: &'static str,
    pub words: Option<&'static str>,
    pub more: &'static str,
}

struct Table {
    rows: Vec<Row>,
    places: HashMap<&'static str, usize>,
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let rows: Vec<Row> = include_str!("properties.txt").lines().map(read).collect();
    let places = rows.iter().enumerate();
    let places = places.map(|(place, row)| (row.name, place)).collect();
    Table { rows, places }
});

fn read(line: &'static str) -> Row {
    let mut cells = line.split(" | ");
    let mut next = || cells.next().unwrap_or("-");
    Row {
        name: next(),
        flags: next(),
        kind: next(),
        words: match next() {
            "-" => None,
            "!" => Some(""),
            words => Some(words),
        },
        more: match next() {
            "-" => "",
            more => more,
        },
    }
}

impl Row {
    pub fn is_built(&self) -> bool {
        !matches!(self.kind, "ignored" | "only" | "unbuilt" | "alias")
    }

    pub fn is_idle(&self) -> bool {
        matches!(self.kind, "ignored" | "only")
    }

    pub fn words(&self) -> &'static str {
        self.words.unwrap_or("")
    }

    pub fn sizes(&self) -> u8 {
        let percent = u8::from(self.kind.contains('%')) * PERCENT;
        percent + u8::from(self.kind.ends_with('-')) * NEGATIVE
    }

    pub fn range(&self) -> (f64, f64) {
        let mut ends = self
            .words()
            .split(' ')
            .map(|end| end.parse().unwrap_or(0.0));
        (ends.next().unwrap_or(0.0), ends.next().unwrap_or(0.0))
    }

    pub fn longhands(&self) -> Option<&'static str> {
        let is_shorthand = !self.more.is_empty() && !matches!(self.kind, "word" | "only");
        is_shorthand.then_some(self.more)
    }
}

pub fn row(name: &str) -> Option<&'static Row> {
    let table = &*TABLE;
    table.places.get(name).map(|place| &table.rows[*place])
}

pub fn built(name: &str) -> Option<&'static Row> {
    row(name).filter(|row| row.is_built())
}

pub fn is_inherited(name: &str) -> bool {
    matches!(name, "font-size-kind" | "font-locale")
        || row(name).is_some_and(|row| row.flags.contains('i'))
}

const HINTS: &[(&str, &str)] = &[
    (
        "all",
        "all takes inherit, initial, unset or revert; otherwise set the properties you want to change",
    ),
    ("src", "it belongs in @font-face"),
    ("size", "it belongs in @page"),
];

pub fn all_names() -> impl Iterator<Item = &'static str> {
    let built = TABLE.rows.iter().filter(|row| row.is_built());
    built.map(|row| row.name)
}

pub fn known(name: &str) -> Option<&'static str> {
    built(name).map(|row| row.name)
}

pub fn unknown(name: &str) -> String {
    if let Some((_, hint)) = HINTS.iter().find(|(known, _)| *known == name) {
        return format!("the property {name} is not supported; {hint}");
    }
    let nearest = all_names().min_by_key(|known| distance(known, name));
    match nearest.filter(|known| distance(known, name) <= 1 + name.len() / 4) {
        Some(near) => format!("the property {name} is not supported; did you mean {near}?"),
        None => {
            format!("the property {name} is not supported; leave it out")
        }
    }
}

fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.bytes().enumerate() {
            let swap = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = swap.min(row[j] + 1).min(corner + 1);
        }
    }
    row[b.len()]
}
