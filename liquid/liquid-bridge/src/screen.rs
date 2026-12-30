use std::collections::VecDeque;
use std::fmt::Write;

use meta_harness_core::hides;

const TAIL: usize = 64 * 1024;
const LIVE_LINES: usize = 64;
const SLACK: usize = 16 * 1024;
const COLUMNS: usize = 1024;
const SEQUENCE: usize = 64;
const STYLES: usize = 2000;
const TAB: usize = 8;
const FILLER: char = '\0';

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Color {
    #[default]
    Default,
    Palette(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TerminalPen {
    pub(crate) foreground: Color,
    pub(crate) background: Color,
    pub(crate) bold: bool,
    pub(crate) dim: bool,
    pub(crate) italic: bool,
    pub(crate) underline: bool,
    pub(crate) inverse: bool,
    pub(crate) strike: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) text: String,
    pub(crate) styles: Vec<(usize, TerminalPen)>,
    pub(crate) first_line: usize,
}

#[derive(Clone)]
struct Cell {
    glyph: char,
    marks: Option<String>,
    pen: TerminalPen,
}

impl Cell {
    fn new(glyph: char, pen: TerminalPen) -> Self {
        Self {
            glyph,
            marks: None,
            pen,
        }
    }

    fn blank() -> Self {
        Self::new(' ', TerminalPen::default())
    }

    fn is_filler(&self) -> bool {
        self.glyph == FILLER
    }
}

#[derive(Default)]
struct Settled {
    text: String,
    styles: Vec<(usize, TerminalPen)>,
    units: usize,
}

impl Settled {
    fn cut(&mut self, least: usize) -> usize {
        let mut gone = 0;
        let end = self.text.char_indices().find_map(|(at, glyph)| {
            if gone >= least && width(glyph) > 0 {
                return Some(at);
            }
            gone += glyph.len_utf16();
            None
        });
        self.text.drain(..end.unwrap_or(self.text.len()));
        self.units -= gone;
        let kept = self.styles.partition_point(|(at, _)| *at <= gone);
        self.styles.drain(..kept.saturating_sub(1));
        for (at, _) in &mut self.styles {
            *at = at.saturating_sub(gone);
        }
        gone
    }
}

#[derive(Default)]
enum Parser {
    #[default]
    Text,
    Escape {
        between: bool,
    },
    Control(String),
    Hidden {
        title: bool,
    },
    HiddenEscape,
}

#[derive(Clone, Copy)]
struct Saved {
    row: usize,
    col: usize,
    pen: Option<TerminalPen>,
}

pub(crate) struct Screen {
    settled: VecDeque<Settled>,
    settled_units: usize,
    grown: usize,
    first_line: usize,
    cut: bool,
    lines: Vec<Vec<Cell>>,
    row: usize,
    col: usize,
    pen: TerminalPen,
    saved: Option<Saved>,
    parser: Parser,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            settled: VecDeque::new(),
            settled_units: 0,
            grown: 0,
            first_line: 0,
            cut: false,
            lines: vec![Vec::new()],
            row: 0,
            col: 0,
            pen: TerminalPen::default(),
            saved: None,
            parser: Parser::Text,
        }
    }
}

fn width(glyph: char) -> usize {
    match u32::from(glyph) {
        0..0x300 => 1,
        0x300..=0x36f
        | 0x483..=0x489
        | 0x591..=0x5bd
        | 0x610..=0x61a
        | 0x64b..=0x65f
        | 0xe31
        | 0xe34..=0xe3a
        | 0xe47..=0xe4e
        | 0x1ab0..=0x1aff
        | 0x1dc0..=0x1dff
        | 0x200b..=0x200f
        | 0x202a..=0x202e
        | 0x2060..=0x206f
        | 0x20d0..=0x20ff
        | 0xfe00..=0xfe0f
        | 0xfe20..=0xfe2f
        | 0xfeff
        | 0xe0000..=0xe0fff => 0,
        0x1100..=0x115f
        | 0x231a..=0x231b
        | 0x23e9..=0x23ec
        | 0x23f0
        | 0x23f3
        | 0x25fd..=0x25fe
        | 0x2614..=0x2615
        | 0x2648..=0x2653
        | 0x267f
        | 0x2693
        | 0x26a1
        | 0x26aa..=0x26ab
        | 0x26bd..=0x26be
        | 0x26c4..=0x26c5
        | 0x26ce
        | 0x26d4
        | 0x26ea
        | 0x26f2..=0x26f3
        | 0x26f5
        | 0x26fa
        | 0x26fd
        | 0x2705
        | 0x270a..=0x270b
        | 0x2728
        | 0x274c
        | 0x274e
        | 0x2753..=0x2755
        | 0x2757
        | 0x2795..=0x2797
        | 0x27b0
        | 0x27bf
        | 0x2b1b..=0x2b1c
        | 0x2b50
        | 0x2b55
        | 0x2e80..=0x303e
        | 0x3041..=0x33ff
        | 0x3400..=0x4dbf
        | 0x4e00..=0x9fff
        | 0xa000..=0xa4cf
        | 0xa960..=0xa97f
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe10..=0xfe19
        | 0xfe30..=0xfe6f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x16fe0..=0x18aff
        | 0x1b000..=0x1b2ff
        | 0x1f004
        | 0x1f0cf
        | 0x1f18e
        | 0x1f191..=0x1f19a
        | 0x1f200..=0x1f320
        | 0x1f32d..=0x1f335
        | 0x1f337..=0x1f37c
        | 0x1f37e..=0x1f393
        | 0x1f3a0..=0x1f3ca
        | 0x1f3cf..=0x1f3d3
        | 0x1f3e0..=0x1f3f0
        | 0x1f3f4
        | 0x1f3f8..=0x1f43e
        | 0x1f440
        | 0x1f442..=0x1f4fc
        | 0x1f4ff..=0x1f53d
        | 0x1f54b..=0x1f54e
        | 0x1f550..=0x1f567
        | 0x1f57a
        | 0x1f595..=0x1f596
        | 0x1f5a4
        | 0x1f5fb..=0x1f64f
        | 0x1f680..=0x1f6c5
        | 0x1f6cc
        | 0x1f6d0..=0x1f6d2
        | 0x1f6d5..=0x1f6d7
        | 0x1f6dc..=0x1f6df
        | 0x1f6eb..=0x1f6ec
        | 0x1f6f4..=0x1f6fc
        | 0x1f7e0..=0x1f7eb
        | 0x1f7f0
        | 0x1f90c..=0x1f93a
        | 0x1f93c..=0x1f945
        | 0x1f947..=0x1f9ff
        | 0x1fa70..=0x1faff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

fn split_wide(line: &mut [Cell], col: usize) {
    if col > 0 && line.get(col).is_some_and(Cell::is_filler) {
        line[col - 1] = Cell::blank();
        line[col] = Cell::blank();
    }
}

fn written_out(line: &[Cell], at: usize, glyph: char) -> bool {
    let next =
        |ahead: usize, glyph: char| line.get(at + ahead).is_some_and(|cell| cell.glyph == glyph);
    match glyph {
        '<' => next(1, 'U') && next(2, '+'),
        ' '..='~' => false,
        _ => hides(glyph),
    }
}

fn units(line: &[Cell]) -> usize {
    let mut units = 0;
    for (at, cell) in line
        .iter()
        .enumerate()
        .filter(|(_, cell)| !cell.is_filler())
    {
        let marks = cell.marks.iter().flat_map(|marks| marks.chars());
        for glyph in std::iter::once(cell.glyph).chain(marks) {
            units += if written_out(line, at, glyph) {
                written_units(glyph)
            } else {
                glyph.len_utf16()
            };
        }
    }
    units
}

fn written_units(glyph: char) -> usize {
    let digits = (32 - u32::from(glyph).leading_zeros()).div_ceil(4) as usize;
    digits.max(4) + 4
}

fn settle(line: &[Cell]) -> Settled {
    let mut settled = Settled::default();
    let mut pen = TerminalPen::default();
    for (at, cell) in line
        .iter()
        .enumerate()
        .filter(|(_, cell)| !cell.is_filler())
    {
        if cell.pen != pen {
            pen = cell.pen;
            settled.styles.push((settled.units, pen));
        }
        let marks = cell.marks.iter().flat_map(|marks| marks.chars());
        for glyph in std::iter::once(cell.glyph).chain(marks) {
            if written_out(line, at, glyph) {
                let _ = write!(settled.text, "<U+{:04X}>", u32::from(glyph));
                settled.units += written_units(glyph);
            } else {
                settled.text.push(glyph);
                settled.units += glyph.len_utf16();
            }
        }
    }
    settled
}

fn cube(value: u8) -> u8 {
    if value == 0 { 0 } else { 55 + value * 40 }
}

fn indexed(index: u8) -> Color {
    match index {
        0..16 => Color::Palette(index),
        16..232 => {
            let at = index - 16;
            Color::Rgb(cube(at / 36), cube(at / 6 % 6), cube(at % 6))
        }
        232.. => {
            let level = 8 + (index - 232) * 10;
            Color::Rgb(level, level, level)
        }
    }
}

fn colored(fields: &[Option<u16>]) -> Option<Color> {
    let level = |at: usize| Some(fields.get(at).copied()?.unwrap_or(0).to_le_bytes()[0]);
    match fields.first().copied()?? {
        5 => u8::try_from(fields.get(1).copied()?.unwrap_or(0))
            .ok()
            .map(indexed),
        2 => Some(Color::Rgb(level(1)?, level(2)?, level(3)?)),
        _ => None,
    }
}

impl TerminalPen {
    fn apply(&mut self, parameters: &str) {
        let groups: Vec<Vec<Option<u16>>> = parameters
            .split(';')
            .map(|group| group.split(':').map(|field| field.parse().ok()).collect())
            .collect();
        let mut index = 0;
        while let Some(group) = groups.get(index) {
            index += 1;
            let code = group[0].unwrap_or(0);
            if matches!(code, 38 | 48 | 58) {
                let color = if group.len() > 1 {
                    let mut fields = group[1..].to_vec();
                    if fields[0] == Some(2) && fields.len() >= 5 {
                        fields.remove(1);
                    }
                    colored(&fields)
                } else {
                    let rest: Vec<Option<u16>> =
                        groups[index..].iter().map(|group| group[0]).collect();
                    index += match rest.first() {
                        Some(Some(5)) => 2,
                        Some(Some(2)) => 4,
                        _ => 1,
                    };
                    colored(&rest)
                };
                match (code, color) {
                    (38, Some(color)) => self.foreground = color,
                    (48, Some(color)) => self.background = color,
                    _ => {}
                }
                continue;
            }
            let palette = |base: u16| Color::Palette((code - base) as u8);
            match code {
                0 => *self = Self::default(),
                1 => self.bold = true,
                2 => self.dim = true,
                3 => self.italic = true,
                4 => self.underline = group.get(1) != Some(&Some(0)),
                7 => self.inverse = true,
                9 => self.strike = true,
                22 => (self.bold, self.dim) = (false, false),
                23 => self.italic = false,
                24 => self.underline = false,
                27 => self.inverse = false,
                29 => self.strike = false,
                30..=37 => self.foreground = palette(30),
                39 => self.foreground = Color::Default,
                40..=47 => self.background = palette(40),
                49 => self.background = Color::Default,
                90..=97 => self.foreground = palette(82),
                100..=107 => self.background = palette(92),
                _ => {}
            }
        }
    }
}

impl Screen {
    pub(crate) fn feed(&mut self, text: &str) {
        for glyph in text.chars() {
            self.take(glyph);
        }
        self.enforce();
    }

    pub(crate) fn cut(&self) -> bool {
        self.cut
    }

    pub(crate) fn shown(&self) -> Shown {
        let live: Vec<Settled> = self.lines.iter().map(|line| settle(line)).collect();
        let mut shown = Shown {
            first_line: self.first_line,
            ..Shown::default()
        };
        let mut units = 0;
        let mut pen = TerminalPen::default();
        for (index, line) in self.settled.iter().chain(&live).enumerate() {
            if index > 0 {
                shown.text.push('\n');
                units += 1;
            }
            let starts = line.styles.first().is_none_or(|(at, _)| *at > 0);
            let first = starts.then_some((0, TerminalPen::default()));
            for (at, next) in first.into_iter().chain(line.styles.iter().copied()) {
                if next != pen {
                    shown.styles.push((units + at, next));
                    pen = next;
                }
            }
            shown.text.push_str(&line.text);
            units += line.units;
        }
        let oldest = shown.styles.len().saturating_sub(STYLES);
        shown.styles.drain(..oldest);
        shown
    }

    fn take(&mut self, glyph: char) {
        match std::mem::take(&mut self.parser) {
            Parser::Text => self.parser = self.print(glyph),
            Parser::Escape { between } => self.escape(glyph, between),
            Parser::Control(mut parameters) => match glyph {
                '\u{1b}' => self.parser = Parser::Escape { between: false },
                '\u{18}' | '\u{1a}' => {}
                '\u{40}'..='\u{7e}' => self.control(&parameters, glyph),
                '\u{80}'.. => {}
                _ => {
                    if glyph >= ' ' {
                        if parameters.len() < SEQUENCE {
                            parameters.push(glyph);
                        }
                    } else {
                        self.act(glyph);
                    }
                    self.parser = Parser::Control(parameters);
                }
            },
            Parser::Hidden { title } => match glyph {
                '\u{18}' | '\u{1a}' | '\u{9c}' => {}
                '\u{7}' if title => {}
                '\n' => self.newline(),
                '\u{1b}' => self.parser = Parser::HiddenEscape,
                _ => self.parser = Parser::Hidden { title },
            },
            Parser::HiddenEscape => {
                if glyph != '\\' {
                    self.escape(glyph, false);
                }
            }
        }
    }

    fn print(&mut self, glyph: char) -> Parser {
        match glyph {
            '\u{1b}' => return Parser::Escape { between: false },
            '\u{9b}' => return Parser::Control(String::new()),
            '\u{9d}' => return Parser::Hidden { title: true },
            '\u{90}' | '\u{98}' | '\u{9e}' | '\u{9f}' => return Parser::Hidden { title: false },
            '\t' | ' '..='\u{7e}' | '\u{a0}'.. => self.write(glyph),
            _ => self.act(glyph),
        }
        Parser::Text
    }

    fn act(&mut self, glyph: char) {
        match glyph {
            '\n' | '\u{b}' | '\u{c}' => self.newline(),
            '\r' => self.col = 0,
            '\u{8}' => self.col = self.col.saturating_sub(1),
            _ => {}
        }
    }

    fn escape(&mut self, glyph: char, between: bool) {
        self.parser = match glyph {
            '\u{1b}' => Parser::Escape { between: false },
            '\0' => Parser::Escape { between },
            '\u{1}'..='\u{1f}' => {
                self.act(glyph);
                if between {
                    Parser::Text
                } else {
                    Parser::Escape { between }
                }
            }
            ' '..='/' => Parser::Escape { between: true },
            _ if between => Parser::Text,
            '[' => Parser::Control(String::new()),
            ']' => Parser::Hidden { title: true },
            'P' | 'X' | '_' | '^' => Parser::Hidden { title: false },
            _ => {
                self.command(glyph);
                Parser::Text
            }
        };
    }

    fn command(&mut self, glyph: char) {
        match glyph {
            'c' => {
                self.forget();
                self.clear();
                self.pen = TerminalPen::default();
                self.saved = None;
            }
            '7' => {
                self.saved = Some(Saved {
                    row: self.row,
                    col: self.col,
                    pen: Some(self.pen),
                });
            }
            '8' => {
                if let Some(saved) = self.saved {
                    self.go(saved.row, saved.col);
                    self.pen = saved.pen.unwrap_or(self.pen);
                }
            }
            'M' if self.row > 0 => self.row -= 1,
            'M' => {
                self.lines.insert(0, Vec::new());
                if self.lines.len() > LIVE_LINES || self.lines.last().is_some_and(Vec::is_empty) {
                    self.lines.pop();
                }
            }
            'E' => self.newline(),
            'D' => {
                let col = self.col;
                self.newline();
                self.col = col;
            }
            _ => {}
        }
    }

    fn write(&mut self, glyph: char) {
        let width = width(glyph);
        if width == 0 {
            let line = &mut self.lines[self.row];
            let end = self.col.min(line.len());
            if let Some(cell) = line[..end].iter_mut().rfind(|cell| !cell.is_filler()) {
                let marks = cell.marks.get_or_insert_default();
                if marks.len() < SEQUENCE {
                    marks.push(glyph);
                    self.grow(glyph.len_utf8());
                }
                return;
            }
        }
        self.put(Cell::new(glyph, self.pen), width.max(1), 1);
    }

    fn put(&mut self, cell: Cell, width: usize, count: usize) {
        let marks = cell.marks.as_ref().map_or(0, String::len);
        let mut cells = vec![cell];
        cells.resize(width, Cell::new(FILLER, self.pen));
        if count > 1 {
            cells = cells.iter().cycle().take(width * count).cloned().collect();
        }
        self.replace(cells);
        self.col += width * count;
        self.grow((width + marks) * count);
    }

    fn replace(&mut self, cells: Vec<Cell>) {
        let col = self.col;
        let line = &mut self.lines[self.row];
        if line.len() < col {
            self.grown += col - line.len();
            line.resize(col, Cell::blank());
        }
        let end = (col + cells.len()).min(line.len());
        split_wide(line, col);
        split_wide(line, end);
        line.splice(col..end, cells);
    }

    fn grow(&mut self, units: usize) {
        self.grown += units;
        if self.grown > SLACK {
            self.enforce();
        }
    }

    fn enforce(&mut self) {
        self.grown = 0;
        let mut lines: VecDeque<usize> = self.lines.iter().map(|line| units(line) + 1).collect();
        let mut live: usize = lines.iter().sum();
        while live > TAIL && self.row > 0 {
            live -= lines.pop_front().unwrap_or_default();
            self.scroll_out();
        }
        if live > TAIL {
            let mut room = TAIL;
            for (row, units) in lines.into_iter().enumerate() {
                if units > room {
                    self.trim(row, units - room);
                }
                room = room.saturating_sub(units);
            }
            live = TAIL - room;
        }
        while let Some(front) = self.settled.front_mut() {
            let over = (self.settled_units + live).saturating_sub(TAIL);
            if over == 0 {
                break;
            }
            self.cut = true;
            if over < front.units && front.units > TAIL / 4 {
                self.settled_units -= front.cut(over);
            } else {
                self.settled_units -= front.units + 1;
                self.settled.pop_front();
                self.first_line += 1;
            }
        }
    }

    fn trim(&mut self, row: usize, least: usize) {
        let line = &mut self.lines[row];
        let mut gone = 0;
        let end = (0..line.len())
            .find(|&at| {
                if gone >= least && !line[at].is_filler() {
                    return true;
                }
                gone += units(&line[at..=at]);
                false
            })
            .unwrap_or(line.len());
        line.drain(..end);
        self.cut = true;
        if row == self.row {
            self.col = self.col.saturating_sub(end);
        }
        if let Some(saved) = self.saved.as_mut().filter(|saved| saved.row == row) {
            saved.col = saved.col.saturating_sub(end);
        }
    }

    fn newline(&mut self) {
        self.row += 1;
        self.col = 0;
        if self.row == self.lines.len() {
            self.lines.push(Vec::new());
        }
        while self.lines.len() > LIVE_LINES {
            self.scroll_out();
        }
        self.grow(1);
    }

    fn scroll_out(&mut self) {
        let line = settle(&self.lines.remove(0));
        self.settled_units += line.units + 1;
        self.settled.push_back(line);
        self.row -= 1;
        if let Some(saved) = &mut self.saved {
            saved.row = saved.row.saturating_sub(1);
        }
    }

    fn forget(&mut self) {
        self.first_line += self.settled.len();
        self.cut |= !self.settled.is_empty();
        self.settled.clear();
        self.settled_units = 0;
    }

    fn clear(&mut self) {
        self.lines = vec![Vec::new()];
        self.go(0, 0);
    }

    fn go(&mut self, row: usize, col: usize) {
        self.row = row.min(LIVE_LINES - 1);
        while self.lines.len() <= self.row {
            self.lines.push(Vec::new());
        }
        self.col = col.min(self.lines[self.row].len().max(COLUMNS));
    }

    fn control(&mut self, parameters: &str, last: char) {
        let valid = |glyph: char| glyph.is_ascii_digit() || glyph == ';' || glyph == ':';
        if !parameters.chars().all(valid) {
            return;
        }
        if last == 'm' {
            return self.pen.apply(parameters);
        }
        let numbers: Vec<Option<usize>> = parameters
            .split(';')
            .map(|number| number.parse().ok())
            .collect();
        let mode = numbers[0].unwrap_or(0);
        let count = mode.max(1);
        let (row, col) = (self.row, self.col);
        match last {
            'A' => self.go(row.saturating_sub(count), col),
            'B' | 'e' => self.go(row.saturating_add(count), col),
            'C' | 'a' => self.go(row, col.saturating_add(count)),
            'D' => self.go(row, col.saturating_sub(count)),
            'E' => self.go(row.saturating_add(count), 0),
            'F' => self.go(row.saturating_sub(count), 0),
            'G' | '`' => self.go(row, count - 1),
            'Z' => self.go(row, col.div_ceil(TAB).saturating_sub(count) * TAB),
            'd' => self.go(count - 1, col),
            'H' | 'f' => {
                let col = numbers.get(1).copied().flatten().unwrap_or(1).max(1);
                self.go(count - 1, col - 1);
            }
            '@' => self.insert_blanks(count),
            'X' => {
                let width = count.min(self.lines[row].len().saturating_sub(col));
                if width > 0 {
                    self.replace(vec![Cell::blank(); width]);
                }
            }
            'b' => self.repeat(count),
            'K' => self.erase(mode),
            'M' => {
                let to = row.saturating_add(count).min(self.lines.len());
                let gone = self.lines.drain(row..to).count();
                self.lines.resize_with(self.lines.len() + gone, Vec::new);
                self.col = 0;
            }
            'L' => {
                let blank = std::iter::repeat_with(Vec::new).take(count.min(LIVE_LINES));
                self.lines.splice(row..row, blank);
                self.lines.truncate(LIVE_LINES);
                self.col = 0;
            }
            'J' => match mode {
                0 => {
                    self.erase(0);
                    self.lines.truncate(row + 1);
                }
                1 => {
                    self.lines[..row].iter_mut().for_each(Vec::clear);
                    self.erase(1);
                }
                2 => self.clear(),
                3 => self.forget(),
                _ => {}
            },
            's' => {
                self.saved = Some(Saved {
                    row,
                    col,
                    pen: None,
                });
            }
            'u' => {
                if let Some(saved) = self.saved {
                    self.go(saved.row, saved.col);
                }
            }
            _ => {}
        }
    }

    fn insert_blanks(&mut self, count: usize) {
        let count = count.min(COLUMNS);
        let blank = Cell::new(' ', self.pen);
        let col = self.col;
        let line = &mut self.lines[self.row];
        if col < line.len() {
            split_wide(line, col);
            line.splice(col..col, std::iter::repeat_n(blank, count));
            self.grow(count);
        }
    }

    fn repeat(&mut self, count: usize) {
        let line = &self.lines[self.row];
        let Some(cell) = line[..self.col.min(line.len())]
            .iter()
            .rfind(|cell| !cell.is_filler())
            .cloned()
        else {
            return;
        };
        let width = width(cell.glyph).max(1);
        self.put(cell, width, count.min(COLUMNS));
    }

    fn erase(&mut self, mode: usize) {
        let col = self.col;
        let line = &mut self.lines[self.row];
        match mode {
            0 => {
                split_wide(line, col);
                line.truncate(col);
            }
            1 => {
                split_wide(line, col + 1);
                line.iter_mut()
                    .take(col + 1)
                    .for_each(|cell| *cell = Cell::blank());
            }
            2 => line.clear(),
            _ => {}
        }
    }
}
