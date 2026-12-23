use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::markdown::{Item, Line};
use crate::page_edit::{inexact, refused};
use crate::page_lines::{Held, Laid, Landing, Stored, calculated, line};
use crate::page_sheet::Sheet;
use crate::{Error, TextMark};

pub(crate) const VALUE_STAYS: &str = "A calculated value in the text stays as it is. Give a passage without \
     it, or move its whole paragraph without changing it.";

struct Seen<'a> {
    text: &'a str,
    written: &'a str,
    before: Option<char>,
    after: Option<char>,
}

impl<'a> Seen<'a> {
    fn at(line: &'a str, at: &Range<usize>) -> Self {
        Self {
            text: &line[at.clone()],
            written: &line[at.clone()],
            before: line[..at.start].chars().next_back(),
            after: line[at.end..].chars().next(),
        }
    }

    fn stands_in(&self, text: &str, at: &Range<usize>) -> bool {
        let one_word = |a: Option<char>, b: Option<char>| match (a, b) {
            (Some(a), Some(b)) => {
                a.is_numeric() && b.is_numeric() || a.is_alphabetic() && b.is_alphabetic()
            }
            _ => false,
        };
        let there = Seen::at(text, at);
        let first = self.text.chars().next();
        let last = self.text.chars().next_back();
        (there.before == self.before || !one_word(there.before, first))
            && (there.after == self.after || !one_word(last, there.after))
    }

    fn places_in(&self, text: &str) -> impl Iterator<Item = Range<usize>> {
        let forms = [
            Some(self.text),
            Some(self.written).filter(|form| *form != self.text),
        ];
        let places = forms.into_iter().flatten().flat_map(|form| {
            let found = text.match_indices(form);
            found.map(|(at, form)| at..at + form.len())
        });
        places.filter(|at| self.stands_in(text, at))
    }
}

fn written_in(item: &Item) -> Vec<&str> {
    match item {
        Item::Code { text, .. } | Item::Math(text) => vec![text],
        Item::Table(rows) => rows.iter().flatten().map(String::as_str).collect(),
        _ => Vec::new(),
    }
}

struct Given {
    sheet: usize,
    line: usize,
    text: String,
    values: Vec<(Range<usize>, Range<usize>, TextMark)>,
}

struct Occurrence<'a> {
    seen: Seen<'a>,
    value: Option<&'a TextMark>,
    beside: String,
    piece: Option<(usize, usize)>,
    stands_in: Option<(usize, usize)>,
    line: (usize, usize),
    carried: bool,
    stays: bool,
    tells: bool,
    near: bool,
}

impl Occurrence<'_> {
    fn apart_from(&self, other: &Self) -> bool {
        let same_place = match self.carried && other.carried {
            true => self.line == other.line,
            false => self.piece.is_some() && self.piece == other.piece,
        };
        self.value == other.value || self.beside != other.beside || same_place
    }
}

fn worded(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

impl Laid<'_> {
    fn freezes(&self, seen: &Seen) -> bool {
        (0..self.after.len()).any(|new| {
            let placed = &self.after[new];
            if !self.sheet.is_new(&placed.at) {
                return false;
            }
            match line(placed) {
                Some(line) => {
                    let text = line.text();
                    seen.places_in(&text).any(|at| self.is_fresh(new, &at))
                }
                None => {
                    let mut texts = written_in(&placed.item).into_iter();
                    texts.any(|text| seen.places_in(text).next().is_some())
                }
            }
        })
    }

    fn given(&self, sheet: usize) -> Result<Vec<Given>, Error> {
        let mut found = Vec::new();
        for (index, placed) in self.read.iter().enumerate() {
            if !self.sheet.gives(&placed.at) {
                continue;
            }
            let first = self.values.partition_point(|held| held.paragraph < index);
            let held = self.values[first..].iter();
            let held = held.take_while(|held| held.paragraph == index);
            let held = held.map(|held| (held.text.clone(), held.source.clone(), held.mark.clone()));
            let mut values: Vec<_> = held.collect();
            let runs = &self.sheet.paragraphs[self.filled[index]].runs;
            if self.outside[index] && runs.iter().any(|run| calculated(&run.marks).is_some()) {
                for Stored { token, text, .. } in self.stored(index)? {
                    if let Some(mark) = token.value {
                        let Some(source) = self.source_of(index, &text) else {
                            return inexact();
                        };
                        values.push((text, source, mark));
                    }
                }
            }
            let text = line(placed).map(Line::text).unwrap_or_default();
            found.push(Given {
                sheet,
                line: index,
                text,
                values,
            });
        }
        Ok(found)
    }

    fn source_of(&self, old: usize, text: &Range<usize>) -> Option<Range<usize>> {
        let placed = &self.read[old];
        let shown = line(placed)?.text();
        let last = shown[text.clone()].char_indices().next_back()?;
        let end = placed.source_of(text.start + last.0)? + last.1.len_utf8();
        Some(placed.source_of(text.start)?..end)
    }

    fn piece_beside(&self, given: &Given, near: &Range<usize>) -> Option<usize> {
        let whole = &self.read[given.line].at;
        let mut source = self.source_of(given.line, near)?;
        if near.start == 0 {
            source.start = whole.start;
        }
        if near.end == given.text.len() {
            source.end = whole.start + self.source()[whole.clone()].trim_end_matches('\n').len();
        }
        self.kept.piece(&source)
    }

    fn occurrences<'a>(&'a self, given: &'a Given, shown: &str) -> Vec<Occurrence<'a>> {
        let values = given.values.iter();
        let mut places: Vec<(Range<usize>, Option<&TextMark>)> = values
            .filter(|(at, ..)| given.text[at.clone()] == *shown)
            .map(|(at, _, mark)| (at.clone(), Some(mark)))
            .collect();
        let alone = Seen {
            text: shown,
            written: shown,
            before: None,
            after: None,
        };
        let free = |at: &Range<usize>| {
            let meets =
                |(value, ..): &(Range<usize>, _, _)| value.start < at.end && at.start < value.end;
            !given.values.iter().any(meets)
        };
        places.extend(
            alone
                .places_in(&given.text)
                .filter(free)
                .map(|at| (at, None)),
        );
        places.sort_by_key(|(at, _)| at.start);
        let carried = self.carried.contains(&given.line);
        let above = given.line.checked_sub(1);
        let neighbor = above
            .or(Some(given.line + 1))
            .and_then(|at| self.read.get(at));
        let mut found = Vec::new();
        for (index, (at, value)) in places.iter().enumerate() {
            let Some(source) = self.source_of(given.line, at) else {
                continue;
            };
            if !self.sheet.gives(&source) {
                continue;
            }
            let start = index.checked_sub(1).map_or(0, |last| places[last].0.end);
            let end = places
                .get(index + 1)
                .map_or(given.text.len(), |next| next.0.start);
            let mut beside = given.text[start..end].to_owned();
            let mut piece = self.piece_beside(given, &(start..end));
            let mut tells = [start..at.start, at.end..end]
                .into_iter()
                .any(|part| worded(&given.text[part]));
            let near = !carried && !tells;
            if carried {
                (beside, piece, tells) = (given.text.clone(), None, true);
            } else if let Some(other) = neighbor.filter(|_| !tells) {
                let text = line(other).map(Line::text).unwrap_or_default();
                let own = &self.read[given.line].at;
                let both = other.at.start.min(own.start)..other.at.end.max(own.end);
                let both = both.start
                    ..both.start + self.source()[both.clone()].trim_end_matches('\n').len();
                (tells, piece) = (worded(&text), self.kept.piece(&both));
                beside = format!("{text}\n{beside}");
            }
            let mut seen = Seen::at(&given.text, at);
            seen.written = &self.source()[source.clone()];
            found.push(Occurrence {
                seen,
                value: *value,
                beside,
                piece: piece.map(|piece| (given.sheet, piece)),
                stands_in: self.kept.piece(&source).map(|piece| (given.sheet, piece)),
                line: (given.sheet, given.line),
                carried,
                stays: carried || self.kept.piece(&source).is_some(),
                tells,
                near,
            });
        }
        found
    }
}

fn writes(sheet: &Sheet, seen: &Seen) -> bool {
    seen.places_in(&sheet.text).any(|at| sheet.is_new(&at))
}

struct Gone {
    sheet: usize,
    paragraph: usize,
}

fn gone_with_values(laid: &[Laid]) -> Vec<(String, Vec<Gone>)> {
    let mut found: Vec<(String, Vec<Gone>)> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for (sheet, laid) in laid.iter().enumerate() {
        let open = laid.values.iter().filter(|held| !held.lands);
        let mut open: Vec<usize> = open.map(|held| held.paragraph).collect();
        open.dedup();
        for paragraph in open {
            if laid.used(paragraph) {
                continue;
            }
            let text = line(&laid.read[paragraph]).map(Line::text);
            let text = text.unwrap_or_default().trim_end().to_owned();
            let place = *places.entry(text.clone()).or_insert_with(|| {
                found.push((text, Vec::new()));
                found.len() - 1
            });
            found[place].1.push(Gone { sheet, paragraph });
        }
    }
    found
}

fn values_of<'a>(laid: &'a [Laid], gone: &'a Gone) -> impl Iterator<Item = &'a Held> {
    let values = &laid[gone.sheet].values;
    let first = values.partition_point(|held| held.paragraph < gone.paragraph);
    let same = |held: &&Held| held.paragraph == gone.paragraph;
    values[first..].iter().take_while(same)
}

pub(crate) fn move_values(laid: &mut [Laid]) -> Result<(), Error> {
    let gone = gone_with_values(laid);
    let mut new_lines: Vec<(usize, usize, String)> = Vec::new();
    if !gone.is_empty() {
        for (sheet, laid) in laid.iter().enumerate() {
            for (new, placed) in laid.after.iter().enumerate() {
                if let Some(line) = line(placed).filter(|_| laid.sheet.is_new(&placed.at)) {
                    new_lines.push((sheet, new, line.text()));
                }
            }
        }
    }
    let mut whole: HashMap<&str, Vec<(usize, usize, usize)>> = HashMap::new();
    for (sheet, new, text) in &new_lines {
        let places = whole.entry(text.trim_end()).or_default();
        places.push((*sheet, *new, 0));
    }
    for (text, gone) in &gone {
        let fresh = |laid: &[Laid], (sheet, new, start): &(usize, usize, usize)| {
            values_of(laid, &gone[0]).all(|held| {
                let at = start + held.text.start..start + held.text.end;
                laid[*sheet].is_fresh(*new, &at)
            })
        };
        let mut places = whole.get(text.as_str()).cloned().unwrap_or_default();
        places.retain(|place| fresh(laid, place));
        let values: usize = values_of(laid, &gone[0]).map(|held| held.text.len()).sum();
        if places.is_empty() && text.len() > values {
            let whole = Seen::at(text, &(0..text.len()));
            for (sheet, new, line) in &new_lines {
                let found = line.match_indices(text.as_str());
                let found = found.filter(|(at, _)| whole.stands_in(line, &(*at..at + text.len())));
                places.extend(found.map(|(at, _)| (*sheet, *new, at)));
            }
            places.retain(|place| fresh(laid, place));
        }
        if places.is_empty() {
            continue;
        }
        let marks = |gone: &Gone| -> Vec<TextMark> {
            values_of(laid, gone)
                .map(|held| held.mark.clone())
                .collect()
        };
        let first = marks(&gone[0]);
        if places.len() != gone.len() || !gone.iter().all(|gone| marks(gone) == first) {
            return refused(VALUE_STAYS);
        }
        for (gone, (sheet, new, start)) in gone.iter().zip(places) {
            let values = values_of(laid, gone).map(|held| Landing {
                text: start + held.text.start..start + held.text.end,
                from: None,
                mark: held.mark.clone(),
            });
            let values: Vec<Landing> = values.collect();
            let landings = &mut laid[sheet].landings[new];
            landings.extend(values);
            landings.sort_by_key(|landed| landed.text.start);
            let from = &mut laid[gone.sheet];
            from.moved.insert(gone.paragraph);
            from.carried.insert(gone.paragraph);
            for held in &mut from.values {
                held.lands |= held.paragraph == gone.paragraph;
            }
        }
    }
    for laid in laid {
        laid.follow_place();
        laid.settle_levels();
    }
    Ok(())
}

pub(crate) fn check_values(laid: &[Laid], sources: &[&Sheet]) -> Result<(), Error> {
    let mut given = Vec::new();
    for (sheet, laid) in laid.iter().enumerate() {
        laid.check_count()?;
        if laid
            .values
            .iter()
            .any(|held| !held.lands && laid.used(held.paragraph))
        {
            return refused(VALUE_STAYS);
        }
        given.extend(laid.given(sheet)?);
    }
    let values = given.iter().flat_map(|given| {
        let values = given.values.iter();
        values.map(|(at, ..)| &given.text[at.clone()])
    });
    let shown: HashSet<&str> = values.collect();
    for shown in shown {
        let found = given
            .iter()
            .flat_map(|given| laid[given.sheet].occurrences(given, shown));
        let found: Vec<Occurrence> = found.collect();
        let known = |one: &&Occurrence| {
            one.tells
                && (one.carried || one.piece.is_some())
                && found.iter().all(|other| one.apart_from(other))
        };
        let (known, mut unclear): (Vec<&Occurrence>, Vec<&Occurrence>) =
            found.iter().partition(known);
        let differs = |one: &&Occurrence| unclear.iter().any(|other| other.value != one.value);
        let near: Vec<&Occurrence> = known
            .into_iter()
            .filter(|one| one.near)
            .filter(differs)
            .collect();
        unclear.extend(near);
        let Some(first) = unclear.first() else {
            continue;
        };
        let one = unclear.iter().all(|one| one.value == first.value);
        let place = first.stands_in;
        let together = place.is_some() && unclear.iter().all(|one| one.stands_in == place);
        let mixed = !one && !together && unclear.iter().any(|one| one.stays);
        let mut values = unclear.iter().filter(|one| one.value.is_some());
        let frozen = values.any(|one| {
            let mut sources = sources.iter();
            laid.iter().any(|laid| laid.freezes(&one.seen))
                || sources.any(|sheet| writes(sheet, &one.seen))
        });
        if mixed || frozen {
            return refused(VALUE_STAYS);
        }
    }
    Ok(())
}
