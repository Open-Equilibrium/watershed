use std::ops::Range;

use automerge::{ROOT, ReadDoc};

use super::{Chance, apply, created, new_page};
use crate::markdown::{self, Item};
use crate::page_sheet::whole;
use crate::section_value::REGISTRY;
use crate::{
    Actor, BlockId, BlockKind, Cell, Created, Document, Error, FieldKind, Layout, MemoryStore,
    Mutation, PageId, Paragraph, Passage, PersonId, Place, SectionEdit, TextMark, TextStyle,
    ViewId, Workspace, model,
};

const WORDS: [&str; 9] = [
    "TBD",
    "TBD",
    "TBD",
    "box",
    "red",
    "4711",
    "hidden",
    "euros.",
    "Größe 🚀",
];

struct Spot {
    block: BlockId,
    at: Range<usize>,
    from: usize,
    paragraph: Paragraph,
}

impl Spot {
    fn formulas(&self) -> Vec<String> {
        formulas(std::slice::from_ref(&self.paragraph))
    }
}

struct Written {
    text: String,
    sheets: Vec<Range<usize>>,
    spots: Vec<Spot>,
    typed: Vec<usize>,
}

type State = (
    Vec<(BlockId, Vec<Paragraph>)>,
    Vec<String>,
    Vec<String>,
    String,
);

impl Written {
    fn texts(&self) -> Vec<String> {
        let mut at = 0;
        let texts = self.sheets.iter().flat_map(|sheet| {
            let tables = self.text[at..sheet.start].matches('\0');
            let mut texts: Vec<String> = tables.map(String::from).collect();
            at = sheet.end;
            texts.push(self.text[sheet.clone()].into());
            texts
        });
        let mut texts: Vec<String> = texts.collect();
        texts.extend(self.text[at..].matches('\0').map(String::from));
        texts
    }
}

struct Desk {
    workspace: Workspace<MemoryStore>,
    page: PageId,
    shown: String,
    hidden: String,
}

fn formulas(paragraphs: &[Paragraph]) -> Vec<String> {
    let runs = paragraphs.iter().flat_map(|paragraph| &paragraph.runs);
    let marks = runs.flat_map(|run| run.marks.iter().map(move |mark| (run, mark)));
    let found = marks.filter_map(|(run, mark)| match mark {
        TextMark::Value { formula, .. } => Some(vec![formula.clone(); run.text.chars().count()]),
        _ => None,
    });
    found.flatten().collect()
}

fn normal(sheets: &[String], indented: bool) -> Vec<String> {
    let items = sheets.iter().flat_map(|sheet| match sheet.as_str() {
        "\0" => vec![Item::Break],
        text => {
            let items = markdown::parse(text).into_iter();
            let shown = |item: &Item| match item {
                Item::Line(line) => !line.text().trim().is_empty(),
                item => *item != Item::Break,
            };
            items.filter(shown).collect()
        }
    });
    let written = |item: Item| markdown::write(None, &[item], &|url| url.to_string());
    let twice = |item| -> String {
        markdown::parse(&written(item))
            .into_iter()
            .map(written)
            .collect()
    };
    let written = items.map(|item| match item {
        Item::Break | Item::Table { .. } => "\0".into(),
        Item::Line(mut line) if !indented => {
            line.indent = 0;
            if line.style == TextStyle::Numbered {
                line.style = TextStyle::Bullet;
            }
            twice(Item::Line(line))
        }
        item => twice(item),
    });
    written.collect()
}

fn places(text: &str, old: &str) -> usize {
    let starts = text.char_indices().map(|(at, _)| at);
    starts.filter(|&at| text[at..].starts_with(old)).count()
}

fn some_words(chance: &mut Chance) -> String {
    let count = 1 + chance.below(3);
    let words: Vec<&str> = (0..count)
        .map(|_| WORDS[chance.below(WORDS.len())])
        .collect();
    words.join(" ")
}

fn long_words(chance: &mut Chance) -> String {
    let words: Vec<String> = (0..1100)
        .map(|_| format!("w{}", chance.below(900)))
        .collect();
    words.join(" ")
}

fn new_items(chance: &mut Chance) -> String {
    let count = 1 + chance.below(3);
    let items: Vec<String> = (0..count)
        .map(|_| match chance.below(6) {
            0 => format!("## {}", some_words(chance)),
            1 => format!("- {}", some_words(chance)),
            2 => "```sh\nls\n```".into(),
            _ => some_words(chance),
        })
        .collect();
    items.join("\n\n")
}

impl Desk {
    fn new() -> Self {
        let mut workspace =
            Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
        let (area, page) = new_page(&mut workspace);
        let mut sum = |name: &str, amount: f64| {
            let table = Mutation::CreateTable {
                id: None,
                area: area.clone(),
                name: name.into(),
            };
            let Created::Table(block) = created(&mut workspace, table) else {
                panic!("a Table")
            };
            let field = Mutation::AddField {
                block: block.clone(),
                place: Place::Last,
                name: "Amount".into(),
                kind: FieldKind::Number,
            };
            let Created::Field(field) = created(&mut workspace, field) else {
                panic!("a field")
            };
            let row = Mutation::AddRow {
                block: block.clone(),
                place: Place::Last,
                cells: vec![(field.clone(), Cell::Number(amount))],
            };
            apply(&mut workspace, row).unwrap();
            format!("SUM({{{block}.{field}}})")
        };
        let (shown, hidden) = (sum("Costs", 4711.), sum("Pay", 9000.));
        Self {
            workspace,
            page,
            shown,
            hidden,
        }
    }

    fn block(&mut self, mutation: Mutation) -> (BlockId, ViewId) {
        let Created::Block { block, view } = created(&mut self.workspace, mutation) else {
            panic!("a Block")
        };
        (block, view)
    }

    fn fill(&mut self, chance: &mut Chance) {
        let mut after = None;
        for part in 0..5 {
            let (page, place) = (self.page.clone(), after.take());
            let (_, view) = match part {
                1 => {
                    let section = Mutation::AddSection {
                        id: None,
                        page: page.clone(),
                        after: place,
                        text: "let TBD = 1;".into(),
                    };
                    let (_, view) = self.block(section);
                    self.block(Mutation::TurnIntoCode {
                        page,
                        view,
                        at: 0,
                        id: None,
                    })
                }
                3 => self.block(Mutation::AddDatabaseBlock {
                    page,
                    after: place,
                    name: "Tasks".into(),
                    layout: Layout::Table,
                    id: None,
                }),
                _ => self.section(place, chance),
            };
            after = Some(view);
        }
    }

    fn section(&mut self, after: Option<ViewId>, chance: &mut Chance) -> (BlockId, ViewId) {
        let lines: Vec<String> = (0..2 + chance.below(6))
            .map(|_| match chance.below(40) {
                0..10 => String::new(),
                10 => long_words(chance),
                _ => some_words(chance),
            })
            .collect();
        let made = self.block(Mutation::AddSection {
            id: None,
            page: self.page.clone(),
            after,
            text: lines.join("\n"),
        });
        let mut edits = Vec::new();
        let mut end = lines.join("\n").encode_utf16().count() + 1;
        for line in lines.iter().rev() {
            let units = |text: &str| text.encode_utf16().count();
            let at = end - units(line) - 1;
            end = at;
            if line.is_empty() {
                continue;
            }
            let style = match chance.below(8) {
                0 => TextStyle::Heading(2),
                1 | 2 => TextStyle::Bullet,
                3 => TextStyle::Todo { done: true },
                4 => TextStyle::Numbered,
                _ => TextStyle::Paragraph,
            };
            if style != TextStyle::Paragraph {
                edits.push(SectionEdit::Style { at, style });
            }
            let level = chance.below(3) as u8;
            if level > 0 && !matches!(style, TextStyle::Paragraph | TextStyle::Heading(_)) {
                edits.push(SectionEdit::Indent { at, level });
            }
            if chance.below(3) == 0 {
                edits.push(SectionEdit::Mark {
                    start: at + 1,
                    end: at + 4,
                    mark: TextMark::Bold,
                });
            }
            let mut places = vec![
                0,
                units(line),
                units(&line.chars().take(3).collect::<String>()),
            ];
            places.extend(line.find(' ').map(|space| units(&line[..=space])));
            if chance.below(3) > 0 {
                let formula = [&self.shown, &self.hidden][chance.below(2)].clone();
                let at = at + 1 + places[chance.below(places.len())];
                edits.push(SectionEdit::Value { at, formula });
            }
        }
        if !edits.is_empty() {
            self.edit(Mutation::EditSection {
                page: self.page.clone(),
                block: made.0.clone(),
                edits,
            })
            .unwrap();
        }
        made
    }

    fn edit(&mut self, mutation: Mutation) -> Result<(), Error> {
        apply(&mut self.workspace, mutation).map(drop)
    }

    fn read(&mut self) -> Written {
        let sheets = self
            .workspace
            .sheets(&self.page, std::slice::from_ref(&self.hidden))
            .unwrap();
        let text = whole(&sheets);
        let (mut spots, mut parts, mut end) = (Vec::new(), Vec::new(), 0);
        for sheet in &sheets {
            if sheet.read.is_none() {
                continue;
            }
            let start = end + text[end..].find(sheet.text.as_str()).unwrap();
            end = start + sheet.text.len();
            parts.push(start..end);
            let filled = sheet.paragraphs.iter();
            let filled = filled.filter(|paragraph| !paragraph.text().trim().is_empty());
            let filled: Vec<_> = filled.collect();
            if filled.is_empty() {
                continue;
            }
            let items = markdown::text_items(&sheet.text);
            assert_eq!(items.len(), filled.len(), "{}", sheet.text);
            for (placed, paragraph) in items.iter().zip(filled) {
                let lead =
                    sheet.text[..placed.at.start].trim_end_matches(['*', '_', '~', '`', '[', '\\']);
                let from = start + lead.len();
                let last = start + sheet.text[..placed.at.end].trim_end_matches('\n').len();
                let above = text[..from].rfind('\n').map_or(0, |at| at + 1);
                let below = text[last..].find('\n').map_or(text.len(), |at| last + at);
                spots.push(Spot {
                    block: sheet.view.as_ref().unwrap().block.clone(),
                    at: above.max(start)..below,
                    from,
                    paragraph: paragraph.clone(),
                });
            }
        }
        Written {
            text,
            sheets: parts,
            spots,
            typed: Vec::new(),
        }
    }

    fn typed_by_a_person(&mut self, spot: &Spot, chance: &mut Chance) {
        let section = self
            .workspace
            .section(&self.page, &spot.block)
            .unwrap()
            .unwrap();
        let widths = section.iter().map(|paragraph| {
            let runs = paragraph.runs.iter();
            let units = runs.map(|run| run.text.encode_utf16().count());
            1 + units.sum::<usize>()
        });
        let widths: Vec<usize> = widths.collect();
        let index = section
            .iter()
            .position(|known| known.id == spot.paragraph.id);
        let index = index.unwrap();
        let at: usize = widths[..index].iter().sum();
        let (at, delete, insert) = match index > 0 && chance.below(2) == 0 {
            true => (at, widths[index], String::new()),
            false => (at + widths[index], 0, " typed".into()),
        };
        self.edit(Mutation::EditSection {
            page: self.page.clone(),
            block: spot.block.clone(),
            edits: vec![SectionEdit::Splice { at, delete, insert }],
        })
        .unwrap();
    }

    fn state(&mut self) -> State {
        let views = self.workspace.views(&self.page, 0, usize::MAX).unwrap();
        let sections = views
            .into_iter()
            .filter(|view| view.kind == BlockKind::Section);
        let sections = sections.map(|view| {
            let paragraphs = self.workspace.section(&self.page, &view.block).unwrap();
            (view.block, paragraphs.unwrap())
        });
        let sections = sections.collect();
        let text = self.read().texts();
        let doc = self.workspace.doc(&Document::Workspace).unwrap();
        let registry = model::child(doc, &ROOT, REGISTRY).map(|map| {
            let entries = doc.map_range(&map, ..);
            let entries = entries.map(|item| format!("{} {:?}", item.key, item.value));
            entries.collect::<Vec<_>>().join("\n")
        });
        let index = self.workspace.store.index_entries();
        (sections, text, index, registry.unwrap_or_default())
    }

    fn agrees_with_a_fresh_read(&mut self, step: &str) {
        let mut store = self.workspace.store.clone();
        store.drop_index();
        let fresh = Workspace::open(store).unwrap();
        assert_eq!(
            self.workspace.store.index_entries(),
            fresh.store.index_entries(),
            "{step}"
        );
        let page = Document::Page(self.page.clone());
        let mut touched = vec![page.clone()];
        let changed = self.workspace.refresh_section_values(&mut touched, None);
        assert_eq!(changed.unwrap(), Vec::new(), "{step}");
        let written = self.workspace.written(&[page, Document::Workspace]);
        assert!(!written, "{step}");
    }
}

#[derive(Clone, Debug)]
struct Step {
    at: Range<usize>,
    new: String,
}

#[derive(Default)]
struct Plan {
    steps: Vec<Step>,
    touched: Vec<usize>,
    append: Option<String>,
    fits: bool,
}

fn apart(text: &str, at: &Range<usize>, new: String) -> String {
    let (before, after) = (&text[..at.start], &text[at.end..]);
    let alone = before.is_empty() || before.ends_with("\n\n") || new.starts_with('\n');
    let new = if alone { new } else { format!("\n{new}") };
    let tight = after.starts_with('\n') && !after.starts_with("\n\n");
    if tight && !new.trim().is_empty() {
        new + "\n"
    } else {
        new
    }
}

impl Plan {
    fn add(&mut self, at: Range<usize>, new: String, touched: Range<usize>) -> bool {
        let apart = |step: &Step| at.end < step.at.start || step.at.end < at.start;
        let free = |spot: &usize| !touched.contains(spot);
        if !self.steps.iter().all(apart) || !self.touched.iter().all(free) {
            return false;
        }
        self.steps.push(Step { at, new });
        self.touched.extend(touched);
        true
    }

    fn act(&mut self, written: &Written, chance: &mut Chance) -> bool {
        let (text, spots) = (&written.text, &written.spots);
        let first = chance.below(spots.len());
        let same = |at: usize| {
            let spot = spots.get(at);
            spot.is_some_and(|spot| spot.block == spots[first].block)
        };
        let mut last = first;
        while chance.below(2) == 0 && same(last + 1) {
            last += 1;
        }
        let touched = first..last + 1;
        let (start, end) = (spots[first].at.start, spots[last].at.end);
        let gone = |first: usize, last: usize| match same(last + 1) {
            true => Some(spots[first].at.start..spots[last + 1].at.start),
            false if first > 0 && same(first - 1) => {
                Some(spots[first - 1].at.end..spots[last].at.end)
            }
            false => None,
        };
        let content = spots[first].from..spots[first].at.end;
        let mut whole =
            |new: String| self.add(start..end, apart(text, &(start..end), new), touched.clone());
        match chance.below(12) {
            0 => gone(first, last).is_some_and(|at| self.add(at, String::new(), touched)),
            1 => {
                let new = apart(text, &(start..start), new_items(chance) + "\n\n");
                self.add(start..start, new, 0..0)
            }
            2 => {
                let new = format!("\n\n{}", new_items(chance));
                self.add(end..end, apart(text, &(end..end), new), 0..0)
            }
            3 => whole(new_items(chance)),
            4 => {
                let words = text[content.clone()]
                    .split(' ')
                    .scan(content.start, |at, word| {
                        let from = *at;
                        *at += word.len() + 1;
                        Some(from..from + word.len())
                    });
                let plain = |at: &Range<usize>| text[at.clone()].chars().all(char::is_alphanumeric);
                let words: Vec<_> = words.filter(plain).collect();
                let Some(word) = words.get(chance.below(words.len().max(1))) else {
                    return false;
                };
                let new = ["", "blue", "TBD box", "4711"][chance.below(4)];
                self.add(word.clone(), new.into(), first..first + 1)
            }
            5 | 6 => {
                let line = text[spots[first].at.clone()].to_owned();
                let Some(at) = gone(first, first) else {
                    return false;
                };
                let alone = spots
                    .iter()
                    .filter(|spot| text[spot.from..spot.at.end] == text[content.clone()]);
                self.fits = self.steps.is_empty() && self.append.is_none() && alone.count() == 1;
                if !self.add(at, String::new(), first..first + 1) {
                    return false;
                }
                let to = spots[chance.below(spots.len())].at.end;
                if chance.below(2) == 0 && self.append.is_none() {
                    self.append = Some(line);
                    return true;
                }
                let new = apart(text, &(to..to), format!("\n\n{line}"));
                if self.add(to..to, new, 0..0) {
                    return true;
                }
                self.fits = false;
                self.append.is_none() && {
                    self.append = Some(line);
                    true
                }
            }
            7 if same(first + 1) => {
                self.fits = self.steps.is_empty() && self.append.is_none();
                let gap = spots[first].at.end..spots[first + 1].from;
                self.add(gap, " ".into(), first..first + 2)
            }
            8 => {
                let line = &text[content];
                if line.contains("$$") {
                    return false;
                }
                let new = match chance.below(3) {
                    0 => format!("```\n{line}\n```"),
                    1 => format!("$$\n{line}\n$$"),
                    _ => format!("| A | B |\n| --- | --- |\n| {line} | 1 |"),
                };
                self.add(
                    start..spots[first].at.end,
                    apart(text, &(start..spots[first].at.end), new),
                    first..first + 1,
                )
            }
            9 => {
                let open = ["```sh\nls", "<!-- note", "~~~", "$$\nx", "<div>"];
                whole(open[chance.below(open.len())].into())
            }
            10 => {
                let marker = ["1. ", "- ", "", "   - ", "> ", "## "][chance.below(6)];
                self.add(start..content.start, marker.into(), first..first + 1)
            }
            11 if text[content.clone()].split(' ').count() > 5 => {
                let line = text[content.clone()].split_once(' ').unwrap();
                let line = line.1.rsplit_once(' ').unwrap();
                let new = format!("New.\n\nFirst {} last", line.0);
                self.add(content, new, first..first + 1)
            }
            _ => {
                let edge = |chance: &mut Chance| {
                    let ends = text[content.clone()].char_indices().map(|(at, _)| at);
                    let ends: Vec<_> = ends.collect();
                    content.start + ends[chance.below(ends.len())]
                };
                let (a, b) = (edge(chance), edge(chance));
                let new = ["", " ", "7", "*", "\n\n"][chance.below(5)];
                self.add(a.min(b)..a.max(b), new.into(), first..first + 1)
            }
        }
    }

    fn wanted(&self, written: &Written) -> (Vec<String>, Vec<Range<usize>>) {
        let mut sheets = Vec::new();
        let mut spots = Vec::new();
        let mut steps = self.steps.clone();
        steps.sort_by_key(|step| step.at.start);
        let mut at = 0;
        let mut steps = steps.into_iter().peekable();
        for sheet in &written.sheets {
            let tables = written.text[at..sheet.start].matches('\0');
            sheets.extend(tables.map(String::from));
            at = sheet.start;
            let mut text = String::new();
            let mut lines = written
                .spots
                .iter()
                .filter(|spot| sheet.start <= spot.at.start && spot.at.end <= sheet.end)
                .peekable();
            loop {
                let below = |at| written.sheets.iter().any(|sheet| sheet.start == at);
                let step = steps.next_if(|step| {
                    step.at.end < sheet.end || step.at.end == sheet.end && !below(step.at.start)
                });
                let until = step.as_ref().map_or(sheet.end, |step| step.at.start);
                while let Some(spot) = lines.next_if(|spot| spot.at.end <= until || step.is_none())
                {
                    let start = (text.len() + spot.at.start).saturating_sub(at);
                    spots.push(start..start + spot.at.len());
                }
                text.push_str(&written.text[at..until]);
                let Some(step) = step else {
                    break;
                };
                while let Some(spot) = lines.next_if(|spot| spot.at.start < step.at.end) {
                    spots.push(text.len()..text.len() + spot.at.len());
                }
                text.push_str(&step.new);
                at = step.at.end;
            }
            at = sheet.end;
            sheets.push(text);
        }
        sheets.extend(written.text[at..].matches('\0').map(String::from));
        if let Some(new) = &self.append {
            match sheets.last_mut().filter(|sheet| *sheet != "\0") {
                Some(last) => *last = format!("{}\n\n{new}\n\n", last.trim_end_matches('\n')),
                None => sheets.push(new.clone()),
            }
        }
        (sheets, spots)
    }

    fn passages(&self, written: &Written, chance: &mut Chance) -> Option<Vec<Passage>> {
        let mut text = written.text.clone();
        let mut left = self.steps.clone();
        let mut sheets = written.sheets.clone();
        let mut passages = Vec::new();
        while !left.is_empty() {
            let step = left.swap_remove(chance.below(left.len()));
            let sheet = sheets
                .iter()
                .rposition(|sheet| sheet.start <= step.at.start && step.at.end <= sheet.end)?;
            passages.push(passage(&text, &sheets[sheet], &step, chance)?);
            text.replace_range(step.at.clone(), &step.new);
            let moved = |place: usize| place + step.new.len() - step.at.len();
            for other in &mut left {
                if other.at.start > step.at.end {
                    other.at = moved(other.at.start)..moved(other.at.end);
                }
            }
            sheets[sheet].end = moved(sheets[sheet].end);
            for sheet in &mut sheets[sheet + 1..] {
                *sheet = moved(sheet.start)..moved(sheet.end);
            }
        }
        if let Some(new) = &self.append {
            let (old, new) = (String::new(), new.clone());
            passages.push(Passage { old, new });
        }
        Some(passages)
    }
}

fn passage(text: &str, sheet: &Range<usize>, step: &Step, chance: &mut Chance) -> Option<Passage> {
    let (mut start, mut end) = (step.at.start, step.at.end);
    while start == end || places(text, &text[start..end]) != 1 {
        let before = text[sheet.start..start].chars().next_back();
        let after = text[end..sheet.end].chars().next();
        match (before, after) {
            (Some(ch), after) if after.is_none() || chance.below(2) == 0 => start -= ch.len_utf8(),
            (_, Some(ch)) => end += ch.len_utf8(),
            _ => return None,
        }
    }
    let new = [
        &text[start..step.at.start],
        &step.new,
        &text[step.at.end..end],
    ];
    Some(Passage {
        old: text[start..end].into(),
        new: new.concat(),
    })
}

fn still_stands(line: &str, wanted: &str, at: &Range<usize>) -> bool {
    let items = markdown::text_items(wanted);
    let mut met = items
        .iter()
        .filter(|placed| placed.at.start < at.end && at.start < placed.at.end);
    let was = markdown::parse(line.trim_start());
    let (Some(placed), None, [Item::Line(was)]) = (met.next(), met.next(), &was[..]) else {
        return false;
    };
    let whole = placed.at.start >= at.start && placed.at.end <= at.end + 1;
    whole
        && matches!(&placed.item, Item::Line(now) if now.runs == was.runs
        && matches!(now.style, TextStyle::Heading(_)) == matches!(was.style, TextStyle::Heading(_)))
}

fn edited_at_random(seed: u64) -> (usize, usize) {
    let owner = Actor::Person(PersonId::new("benni"));
    let mut chance = Chance(seed);
    let mut desk = Desk::new();
    desk.fill(&mut chance);
    let (mut done, mut refused) = (0, 0);
    for step in 0..8 {
        let read = desk.workspace.page_version(&desk.page).unwrap().unwrap();
        let mut written = desk.read();
        if chance.below(4) == 0 {
            let spot = chance.below(written.spots.len());
            desk.typed_by_a_person(&written.spots[spot], &mut chance);
            let newer = desk.workspace.newer_than(&desk.page, &read).unwrap();
            assert!(!newer.is_empty(), "seed {seed} step {step}");
            let known = written.spots;
            written = desk.read();
            written.typed = (0..written.spots.len())
                .filter(|&at| {
                    !known
                        .iter()
                        .any(|was| was.paragraph == written.spots[at].paragraph)
                })
                .collect();
        }
        let mut plan = Plan::default();
        let acts = 1 + chance.below(3);
        let acted = (0..acts)
            .filter(|_| plan.act(&written, &mut chance))
            .count();
        plan.fits &= acted == 1;
        if written.typed.iter().any(|at| plan.touched.contains(at)) {
            continue;
        }
        let Some(passages) = plan.passages(&written, &mut chance) else {
            continue;
        };
        if passages.is_empty() {
            continue;
        }
        let (wanted, moved) = plan.wanted(&written);
        let named = format!(
            "seed {seed} step {step}: {passages:?} in\n{}\nwanted\n{}",
            written.text,
            wanted.join("\n~~\n")
        );
        let outside: Vec<usize> = (0..written.spots.len())
            .filter(|at| !plan.touched.contains(at))
            .collect();
        let texts: Vec<&String> = wanted.iter().filter(|text| *text != "\0").collect();
        let falls = |&&at: &&usize| {
            let spot = &written.spots[at];
            let sheets = &written.sheets;
            let sheet = sheets
                .iter()
                .position(|sheet| sheet.start <= spot.at.start && spot.at.end <= sheet.end);
            let line = &written.text[spot.at.clone()];
            !still_stands(line, texts[sheet.unwrap()], &moved[at])
        };
        let fallen: Vec<usize> = outside.iter().filter(falls).copied().collect();
        let given = |at: &usize| {
            let spot = &written.spots[*at];
            let text = &written.text[spot.from..spot.at.end];
            let opens = |text: &str| {
                let open = ["```", "~~~", "$$", "<", "|"].iter();
                open.map(|open| text.matches(open).count()).sum::<usize>()
            };
            passages.iter().any(|passage| {
                passage.old.contains(text) && opens(&passage.new) > opens(&passage.old)
            })
        };
        let stands = fallen.is_empty();
        let swallowed = !fallen.iter().all(given);
        let outside: Vec<usize> = outside
            .into_iter()
            .filter(|at| !fallen.contains(at))
            .collect();
        let before = desk.state();
        let values = values(&before);
        let edit = Mutation::EditPage {
            page: desk.page.clone(),
            read,
            passages,
            hidden: vec![desk.hidden.clone()],
        };
        let touched = plan.touched.iter().map(|&at| &written.spots[at]);
        let held: Vec<String> = touched.clone().flat_map(Spot::formulas).collect();
        match desk.edit(edit) {
            Err(error) => {
                let why = match error {
                    Error::NoChange => normal(&wanted, false) == normal(&written.texts(), false),
                    Error::Refused(_) => !stands || !held.is_empty() && !plan.fits,
                    _ => false,
                };
                assert!(why, "{error:?} at {named}");
                assert_eq!(desk.state(), before, "{named}");
                refused += 1;
                continue;
            }
            Ok(()) => done += 1,
        }
        assert!(!swallowed, "swallowed at {named}");
        let after = desk.state();
        let same = normal(&after.1, true) == normal(&wanted, true);
        let orphans = outside
            .iter()
            .any(|&at| written.spots[at].paragraph.indent > 0);
        if !same {
            assert!(orphans, "{}\nafter {named}", after.1.join("\n~~\n"));
            assert_eq!(normal(&after.1, false), normal(&wanted, false), "{named}");
        }
        let now = desk.read().spots;
        let without_id =
            |paragraph: &Paragraph| (paragraph.style, paragraph.indent, paragraph.runs.clone());
        for &at in &outside {
            let was = &written.spots[at].paragraph;
            let kept = now.iter().any(|now| now.paragraph == *was);
            let twin = touched.clone().any(|spot| {
                without_id(&spot.paragraph) == without_id(was)
                    && now.iter().any(|now| now.paragraph == spot.paragraph)
            });
            assert!(kept || twin, "{was:?}\nafter {named}");
        }
        for (formula, shown) in [(&desk.shown, "4711"), (&desk.hidden, "hidden")] {
            let count = |values: &[String]| values.iter().filter(|value| *value == formula).count();
            let (had, has) = (count(&values), count(&self::values(&after)));
            let typed = |text: &str, values: usize| text.matches(shown).count() - values;
            assert!(
                has <= had && (!plan.fits || has == had),
                "{had} {has} {named}"
            );
            if has < had {
                let (was, is) = (
                    typed(&before.1.concat(), had),
                    typed(&after.1.concat(), has),
                );
                assert!(
                    is <= was,
                    "frozen {shown}: {}\nafter {named}",
                    after.1.concat()
                );
            }
        }
        desk.agrees_with_a_fresh_read(&named);
        desk.workspace.undo(&owner).unwrap().unwrap();
        assert_eq!(desk.state(), before, "undo at {named}");
        if chance.below(4) > 0 {
            desk.workspace.redo(&owner).unwrap().unwrap();
            assert_eq!(desk.state(), after, "redo at {named}");
        }
    }
    (done, refused)
}

fn values(state: &State) -> Vec<String> {
    let sections = state.0.iter();
    sections
        .flat_map(|(_, section)| formulas(section))
        .collect()
}

#[test]
fn any_passages_change_only_their_own_text_and_go_back_exactly() {
    let (mut done, mut refused) = (0, 0);
    for seed in [0, 1, 2, 3, 49, 208, 789, 790] {
        let (more, less) = edited_at_random(seed);
        (done, refused) = (done + more, refused + less);
    }
    assert!(done > 25 && refused > 10, "{done} {refused}");
}

#[test]
fn places_in_a_text_with_other_line_ends_point_into_that_text() {
    let text = "Größe\r\n\r\n- **böse**\r\n- 🚀 los\r\n";
    let shown: Vec<&str> = markdown::text_items(text)
        .iter()
        .map(|placed| text[placed.at.clone()].trim_end())
        .collect();
    assert_eq!(shown, ["Größe", "böse", "🚀 los"]);
}
