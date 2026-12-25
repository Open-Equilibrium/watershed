use std::collections::HashMap;
use std::ops::Range;

use automerge::{ROOT, ReadDoc};

use super::{Chance, apply, created, new_page};
use crate::markdown::{self, Item};
use crate::page_edit::PassageError;
use crate::page_sheet::Sheet;
use crate::section_value::REGISTRY;
use crate::{
    Actor, BlockId, BlockKind, Cell, Created, Document, Error, FieldKind, Layout, MemoryStore,
    Mutation, PageId, Paragraph, Passage, Permission, PersonId, Place, SectionEdit, TextMark,
    TextStyle, ViewId, Workspace, model,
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

const LINK: &str = "](liquid://value/";
const HIDDEN: Range<usize> = 2..4;

fn links(text: &str) -> Vec<(Range<usize>, &str)> {
    let found = text.match_indices(LINK).filter_map(|(at, _)| {
        let id = at + LINK.len();
        let end = id + text[id..].find(')')?;
        let opens = |start: &usize| !text[..*start].ends_with('\\');
        let mut starts = text[..=at].rmatch_indices('[').map(|(start, _)| start);
        opens(&at).then_some((starts.find(opens)?..end + 1, &text[id..end]))
    });
    found.collect()
}

struct Spot {
    block: BlockId,
    at: Range<usize>,
    from: usize,
    paragraph: Paragraph,
}

impl Spot {
    fn is_listed(&self) -> bool {
        let style = self.paragraph.style;
        !matches!(
            style,
            TextStyle::Paragraph | TextStyle::Heading(_) | TextStyle::Quote
        )
    }
}

struct Written {
    text: String,
    sheets: Vec<(Range<usize>, bool)>,
    spots: Vec<Spot>,
    typed: Vec<usize>,
}

type State = (Vec<(BlockId, Vec<Paragraph>)>, String, Vec<String>, String);

impl Written {
    fn line(&self, spot: &Spot) -> &str {
        &self.text[spot.from..spot.at.end]
    }
}

struct Desk {
    workspace: Workspace<MemoryStore>,
    page: PageId,
    formulas: Vec<String>,
}

fn reads_otherwise(state: &State, block: &BlockId, was: &Paragraph) -> bool {
    let (_, now) = state.0.iter().find(|(known, _)| known == block).unwrap();
    let mut before = now.clone();
    let place = before.iter().position(|known| known.id == was.id).unwrap();
    before[place].indent = was.indent;
    let text = |paragraphs: Vec<Paragraph>| {
        let lines = paragraphs.into_iter().map(crate::page_edit::line_of);
        markdown::copy(&lines.collect::<Vec<_>>())
    };
    text(before) != text(now.clone())
}

fn unmoved(mut paragraph: Paragraph) -> Paragraph {
    for mark in paragraph.runs.iter_mut().flat_map(|run| &mut run.marks) {
        if let TextMark::Value { id, .. } = mark {
            *id = None;
        }
    }
    paragraph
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

fn items_of(text: &str) -> Vec<Item> {
    page_items(&format!("# Plan\n\n{text}"))
}

fn page_items(page: &str) -> Vec<Item> {
    let items = markdown::text_items(page).into_iter().skip(1);
    let items = items.map(|placed| match placed.item {
        Item::Table(_) => Item::Table(Vec::new()),
        Item::Line(line) if line.text() == "\0" => Item::Table(Vec::new()),
        Item::Code { language, text, .. } => Item::Code {
            closed: true,
            language,
            text: text.split('\n').filter(|line| !line.is_empty()).collect(),
        },
        item => item,
    });
    let shown = items.filter(|item| match item {
        Item::Line(line) => !line.text().trim().is_empty(),
        _ => true,
    });
    shown.collect()
}

fn normal(items: Vec<Item>, indented: bool) -> String {
    let is_line = |item: Option<&Item>| matches!(item, Some(Item::Line(_)));
    let mut shown: Vec<Item> = Vec::new();
    let mut items = items.into_iter().peekable();
    while let Some(mut item) = items.next() {
        if item == Item::Break && !(is_line(shown.last()) && is_line(items.peek())) {
            continue;
        }
        if let Item::Line(line) = &mut item
            && !indented
        {
            line.indent = 0;
            if line.style == TextStyle::Numbered {
                line.style = TextStyle::Bullet;
            }
        }
        shown.push(item);
    }
    let write = |items: &[Item]| markdown::write(None, items, &|url| url.to_string());
    let written = write(&shown);
    write(&items_of(&written))
}

fn wanted_items(sheets: &[(bool, String)]) -> Vec<Item> {
    let mut items = Vec::new();
    let mut above = false;
    for (is_text, text) in sheets {
        if *is_text && above {
            items.push(Item::Break);
        }
        above = *is_text;
        items.extend(items_of(text));
    }
    items
}

#[derive(Clone, Copy, PartialEq)]
enum Misuse {
    None,
    Maybe,
    Sure,
}

fn address_count(texts: &[&str], id: &str) -> usize {
    let counts = texts.iter().map(|text| {
        let after = text.split("liquid://value/").skip(1);
        after.filter(|text| text.starts_with(id)).count()
    });
    counts.sum()
}

fn misuse(before: &str, sheets: &[(bool, String)], known: &HashMap<String, String>) -> Misuse {
    let mut named = Vec::new();
    for (_, text) in sheets.iter().filter(|(is_text, _)| *is_text) {
        for item in items_of(text) {
            if let Item::Line(line) = item {
                let marks = line.runs.into_iter().flat_map(|(_, marks)| marks);
                named.extend(marks.filter_map(|mark| match mark {
                    TextMark::Link(url) => url.strip_prefix("liquid://value/").map(String::from),
                    _ => None,
                }));
            }
        }
    }
    let texts: Vec<&str> = sheets.iter().map(|(_, text)| text.as_str()).collect();
    let mut found = Misuse::None;
    for id in known.keys() {
        let stands = named.iter().filter(|named| *named == id).count();
        let elsewhere = address_count(&texts, id) - stands;
        found = match stands {
            0 if elsewhere >= address_count(&[before], id) && elsewhere > 0 => Misuse::Sure,
            1 if elsewhere == 0 => found,
            0 | 1 if elsewhere > 0 && found == Misuse::None => Misuse::Maybe,
            0 | 1 => found,
            _ => Misuse::Sure,
        };
        if found == Misuse::Sure {
            break;
        }
    }
    match named.iter().all(|id| known.contains_key(id)) {
        true => found,
        false => Misuse::Sure,
    }
}

fn places(text: &str, old: &str) -> usize {
    let starts = text.char_indices().map(|(at, _)| at);
    starts.filter(|&at| text[at..].starts_with(old)).count()
}

fn as_read(title: &str, sheets: &[(BlockKind, Option<String>)]) -> (String, Vec<Range<usize>>) {
    let mut text = format!("# {title}\n\n");
    let mut parts = Vec::new();
    let mut above = None;
    for (kind, written) in sheets {
        let is_text = *kind == BlockKind::Section;
        if is_text && above == Some(true) {
            text.push_str("---\n\n");
        }
        above = Some(is_text);
        let start = text.len();
        match written {
            Some(written) if !written.trim().is_empty() => text.push_str(written),
            Some(_) => {}
            None => text.push_str("\0\n\n"),
        }
        if written.is_some() {
            parts.push(start..text.len());
        }
    }
    text.pop();
    for part in &mut parts {
        *part = part.start.min(text.len())..part.end.min(text.len());
    }
    (text, parts)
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
        .map(|_| match chance.below(8) {
            0 => format!("## {}", some_words(chance)),
            1 => format!("- {}", some_words(chance)),
            2 => "```sh\nls\n```".into(),
            3 => format!("---\n\n{}\n\n---", some_words(chance)),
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
        let formulas = vec![
            sum("Costs", 4711.),
            sum("Fees", 4711.),
            sum("Pay", 9000.),
            sum("Bonus", 9001.),
            "3 / 2".into(),
            "CONCAT(\"a*\", \"b\")".into(),
        ];
        Self {
            workspace,
            page,
            formulas,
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
            let level = [0, 1, 2, 6][chance.below(4)];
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
                let formula = self.formulas[chance.below(self.formulas.len())].clone();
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

    fn hidden(&self) -> &[String] {
        &self.formulas[HIDDEN]
    }

    fn title(&mut self) -> String {
        let area = self.workspace.area_of(&self.page).unwrap();
        let entry = self.workspace.page_entry(&area, &self.page).unwrap();
        entry.unwrap().title
    }

    fn shown_markdown(&mut self) -> String {
        let read = self.workspace.page_markdown(&Permission::Owner, &self.page);
        read.unwrap().0
    }

    fn kinds(
        sheets: &[Sheet],
        text: impl Fn(&Sheet) -> String,
    ) -> Vec<(BlockKind, Option<String>)> {
        let kinds = sheets.iter().map(|sheet| {
            let kind = sheet.view.as_ref().unwrap().kind.clone();
            (kind, sheet.read.is_some().then(|| text(sheet)))
        });
        kinds.collect()
    }

    fn read(&mut self) -> Written {
        let title = self.title();
        let shown = self.workspace.sheets(&self.page, &[]).unwrap().0;
        let text = as_read(&title, &Self::kinds(&shown, |sheet| sheet.text.clone())).0;
        let tables = shown.iter().filter(|sheet| sheet.read.is_none());
        let text = tables.fold(text, |text, sheet| {
            let block = &sheet.view.as_ref().unwrap().block;
            let table = self.workspace.block_markdown(&self.page, block).unwrap();
            text.replacen('\0', table.trim_end(), 1)
        });
        assert_eq!(text, self.shown_markdown(), "the text as it is read");
        let hidden = self.hidden().to_vec();
        let sheets = self.workspace.sheets(&self.page, &hidden).unwrap().0;
        let (text, parts) = as_read(&title, &Self::kinds(&sheets, |sheet| sheet.text.clone()));
        let is_text = |sheet: &Sheet| sheet.view.as_ref().unwrap().kind == BlockKind::Section;
        let is_text = sheets
            .iter()
            .filter(|sheet| sheet.read.is_some())
            .map(is_text);
        let mut spots = Vec::new();
        let written = sheets.iter().filter(|sheet| sheet.read.is_some());
        for (sheet, part) in written.zip(&parts) {
            let start = part.start;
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
                    paragraph: unmoved(paragraph.clone()),
                });
            }
        }
        Written {
            text,
            sheets: parts.into_iter().zip(is_text).collect(),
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

    fn values(&mut self) -> HashMap<String, String> {
        let views = self.workspace.views(&self.page, 0, usize::MAX).unwrap();
        let sections = views
            .into_iter()
            .filter(|view| view.kind == BlockKind::Section);
        let paragraphs = sections.flat_map(|view| {
            let section = self.workspace.section(&self.page, &view.block);
            section.unwrap().unwrap()
        });
        let formulas = formulas(&paragraphs.collect::<Vec<_>>());
        let ids = self.workspace.value_ids(&self.page).unwrap();
        assert_eq!(ids.len(), formulas.len());
        let count = ids.len();
        let values: HashMap<_, _> = ids.into_iter().zip(formulas).collect();
        assert_eq!(values.len(), count);
        values
    }

    fn state(&mut self) -> State {
        let views = self.workspace.views(&self.page, 0, usize::MAX).unwrap();
        let sections = views
            .into_iter()
            .filter(|view| view.kind == BlockKind::Section);
        let sections = sections.map(|view| {
            let paragraphs = self.workspace.section(&self.page, &view.block).unwrap();
            let paragraphs = paragraphs.unwrap().into_iter().map(unmoved);
            (view.block, paragraphs.collect())
        });
        let sections = sections.collect();
        let text = self.shown_markdown();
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

#[derive(Clone, Default)]
struct Plan {
    steps: Vec<Step>,
    touched: Vec<usize>,
    append: Option<String>,
    reparents: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Unplaced {
    Several,
    Crossing,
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
        let marked = written.line(&spots[first]).to_owned();
        let mut whole =
            |new: String| self.add(start..end, apart(text, &(start..end), new), touched.clone());
        match chance.below(20) {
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
                self.reparents |= word.start == content.start && new.is_empty();
                text[word.clone()] != *new && self.add(word.clone(), new.into(), first..first + 1)
            }
            5 | 6 => {
                let line = text[spots[first].at.clone()].to_owned();
                let to = spots[chance.below(spots.len())].at.end;
                let append = chance.below(2) == 0;
                let mut moved = self.clone();
                let only = first..first + 1;
                if !gone(first, first).is_some_and(|at| moved.add(at, String::new(), only)) {
                    return false;
                }
                let new = apart(text, &(to..to), format!("\n\n{line}"));
                if append || !moved.add(to..to, new, 0..0) {
                    if moved.append.is_some() {
                        return false;
                    }
                    moved.append = Some(line);
                }
                *self = moved;
                true
            }
            7 if same(first + 1) => {
                let gap = spots[first].at.end..spots[first + 1].from;
                self.add(gap, " ".into(), first..first + 2)
            }
            8 => {
                let line = marked;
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
                let child = spots.get(first + 1).filter(|_| same(first + 1));
                let child = child.is_some_and(|spot| {
                    spot.is_listed() && spot.paragraph.indent > spots[first].paragraph.indent
                });
                self.reparents |= child && ["1. ", "   - "].contains(&marker);
                self.add(start..content.start, marker.into(), first..first + 1)
            }
            11 if marked.split(' ').count() > 5 => {
                let line = marked.split_once(' ').unwrap();
                let line = line.1.rsplit_once(' ').unwrap();
                let new = format!("New.\n\nFirst {} last", line.0);
                self.add(content, new, first..first + 1)
            }
            12 => {
                let second = first + 1 + chance.below(3);
                let Some(other) = spots.get(second) else {
                    return false;
                };
                let relabeled = |line: &str| match line.split_once(' ') {
                    Some((label, rest)) => format!("{label}: {rest}"),
                    None => format!("{line}:"),
                };
                let (above, below) = (relabeled(written.line(other)), relabeled(&marked));
                if same(second) && second == first + 1 && chance.below(2) == 0 {
                    let gap = &text[content.end..other.from];
                    let new = format!("{above}{gap}{below}");
                    return self.add(content.start..other.at.end, new, first..second + 1);
                }
                let mut swapped = self.clone();
                let both = swapped.add(content, above, touched.start..first + 1)
                    && swapped.add(other.from..other.at.end, below, second..second + 1);
                if both {
                    *self = swapped;
                }
                both
            }
            13 => {
                let spaces: Vec<usize> = marked.match_indices(' ').map(|(at, _)| at).collect();
                let Some(&at) = spaces.get(chance.below(spaces.len().max(1))) else {
                    return false;
                };
                let new = format!("{} {}", &marked[at + 1..], &marked[..at]);
                self.add(content, new, first..first + 1)
            }
            14 | 15 => {
                let spot = &spots[first];
                if !spot.is_listed() {
                    return false;
                }
                let line = &text[spot.at.clone()];
                let pad = line.len() - line.trim_start_matches(' ').len();
                let wide = line[pad..].starts_with(|ch: char| ch.is_ascii_digit());
                let deeper = [0, if wide { 3 } else { 2 }][chance.below(2)];
                let words = some_words(chance);
                if chance.below(3) == 0 {
                    let new = format!("{}- {words}\n", " ".repeat(pad));
                    return self.add(start..start, new, 0..0);
                }
                let new = format!("\n{}- {words}", " ".repeat(pad + deeper));
                self.add(spot.at.end..spot.at.end, new, 0..0)
            }
            16..=18 => {
                let links = links(text);
                let Some((link, id)) = links.get(chance.below(links.len().max(1))) else {
                    return false;
                };
                let holds = |spot: &Spot| spot.at.start <= link.start && link.end <= spot.at.end;
                let from = spots.iter().position(holds).unwrap();
                let below = chance.below(spots.len());
                let (to, into) = (spots[below].at.end, below..below + 1);
                let named = format!("[{}{LINK}{id})", some_words(chance));
                let mut moved = self.clone();
                let done = match chance.below(5) {
                    0 => moved.add(link.clone(), "4711".into(), from..from + 1),
                    1 => moved.add(link.clone(), named, from..from + 1),
                    2 => moved.add(to..to, format!(" {named}"), into),
                    _ => {
                        moved.add(link.clone(), "TBD".into(), from..from + 1)
                            && moved.add(to..to, format!(" {named}"), into)
                    }
                };
                if done {
                    *self = moved;
                }
                done
            }
            _ => {
                let edge = |chance: &mut Chance| {
                    let ends = text[content.clone()].char_indices().map(|(at, _)| at);
                    let ends: Vec<_> = ends.collect();
                    content.start + ends[chance.below(ends.len())]
                };
                let (a, b) = (edge(chance), edge(chance));
                let new = ["", " ", "7", "*", "\n\n"][chance.below(5)];
                let rest = &text[a.max(b)..content.end];
                self.reparents |=
                    a.min(b) == content.start && format!("{new}{rest}").starts_with(' ');
                self.add(a.min(b)..a.max(b), new.into(), first..first + 1)
            }
        }
    }

    fn wanted(&self, written: &Written) -> (Vec<(bool, String)>, Vec<Range<usize>>) {
        let mut sheets = Vec::new();
        let mut spots = Vec::new();
        let mut steps = self.steps.clone();
        steps.sort_by_key(|step| step.at.start);
        let mut at = 0;
        let mut steps = steps.into_iter().peekable();
        for (sheet, is_text) in &written.sheets {
            let tables = written.text[at..sheet.start].matches('\0');
            sheets.extend(tables.map(|table| (false, table.to_owned())));
            at = sheet.start;
            let mut text = String::new();
            let mut lines = written
                .spots
                .iter()
                .filter(|spot| sheet.start <= spot.at.start && spot.at.end <= sheet.end)
                .peekable();
            loop {
                let below = |at| written.sheets.iter().any(|(sheet, _)| sheet.start == at);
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
            sheets.push((*is_text, text));
        }
        let tables = written.text[at..].matches('\0');
        sheets.extend(tables.map(|table| (false, table.to_owned())));
        if let Some(new) = &self.append {
            match sheets.last_mut().filter(|(is_text, _)| *is_text) {
                Some((_, last)) => *last = format!("{}\n\n{new}", last.trim_end_matches('\n')),
                None => sheets.push((true, new.clone())),
            }
        }
        for (_, sheet) in &mut sheets {
            sheet.truncate(sheet.trim_end_matches('\n').len());
        }
        (sheets, spots)
    }

    fn passages(
        &self,
        written: &Written,
        chance: &mut Chance,
    ) -> Option<(Vec<Passage>, Option<Unplaced>)> {
        let mut text = written.text.clone();
        let mut left = self.steps.clone();
        let sheets = written.sheets.iter().map(|(sheet, _)| sheet.clone());
        let mut sheets: Vec<Range<usize>> = sheets.collect();
        let mut passages = Vec::new();
        let mut unplaced = None;
        while !left.is_empty() {
            let step = left.swap_remove(chance.below(left.len()));
            let sheet = sheets
                .iter()
                .rposition(|sheet| sheet.start <= step.at.start && step.at.end <= sheet.end)?;
            let at = match chance.below(4) {
                0 => around(&text, &step, chance)?,
                _ => only_place(&text, &sheets[sheet], &step, chance)?,
            };
            if unplaced.is_none() {
                let inside = sheets[sheet].start <= at.start && at.end <= sheets[sheet].end;
                unplaced = match (places(&text, &text[at.clone()]), inside) {
                    (1, true) => None,
                    (1, false) => Some(Unplaced::Crossing),
                    _ => Some(Unplaced::Several),
                };
            }
            passages.push(passage(&text, at, &step));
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
        Some((passages, unplaced))
    }
}

fn around(text: &str, step: &Step, chance: &mut Chance) -> Option<Range<usize>> {
    let (mut start, mut end) = (step.at.start, step.at.end);
    let wider = usize::from(start == end) + chance.below(4);
    for _ in 0..wider {
        match (
            text[..start].chars().next_back(),
            text[end..].chars().next(),
        ) {
            (Some(ch), after) if after.is_none() || chance.below(2) == 0 => start -= ch.len_utf8(),
            (_, Some(ch)) => end += ch.len_utf8(),
            _ => return None,
        }
    }
    Some(start..end)
}

fn only_place(
    text: &str,
    sheet: &Range<usize>,
    step: &Step,
    chance: &mut Chance,
) -> Option<Range<usize>> {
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
    Some(start..end)
}

fn passage(text: &str, at: Range<usize>, step: &Step) -> Passage {
    let new = [
        &text[at.start..step.at.start],
        &step.new,
        &text[step.at.end..at.end],
    ];
    Passage {
        old: text[at].into(),
        new: new.concat(),
    }
}

fn still_stands(line: &str, wanted: &str, at: &Range<usize>) -> bool {
    let items = markdown::text_items(wanted);
    let mut met = items
        .iter()
        .filter(|placed| placed.at.start < at.end && at.start < placed.at.end);
    let was = markdown::text_items(line.trim_start());
    let (Some(placed), None, [was]) = (met.next(), met.next(), &was[..]) else {
        return false;
    };
    let Item::Line(was) = &was.item else {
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
        if written.spots.is_empty() {
            break;
        }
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
        for _ in 0..acts {
            plan.act(&written, &mut chance);
        }
        if written.typed.iter().any(|at| plan.touched.contains(at)) {
            continue;
        }
        let Some((passages, unplaced)) = plan.passages(&written, &mut chance) else {
            continue;
        };
        if passages.is_empty() {
            continue;
        }
        let (wanted, moved) = plan.wanted(&written);
        let texts = wanted.iter().map(|(_, text)| text.as_str());
        let shown = texts.clone().collect::<Vec<_>>().join("\n~~\n");
        let named = format!(
            "seed {seed} step {step}: {passages:?} in\n{}\nwanted\n{}",
            written.text, shown
        );
        let outside: Vec<usize> = (0..written.spots.len())
            .filter(|at| !plan.touched.contains(at))
            .collect();
        let texts: Vec<&str> = texts.filter(|text| *text != "\0").collect();
        let falls = |&&at: &&usize| {
            let spot = &written.spots[at];
            let mut sheets = written.sheets.iter();
            let sheet = sheets
                .position(|(sheet, _)| sheet.start <= spot.at.start && spot.at.end <= sheet.end);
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
        let values = desk.values();
        let misused = misuse(&written.text, &wanted, &values);
        let hidden = desk.hidden().to_vec();
        let edit = Mutation::EditPage {
            page: desk.page.clone(),
            read,
            passages,
            hidden,
        };
        let touched = plan.touched.iter().map(|&at| &written.spots[at]);
        let deep = written.spots.iter().any(|spot| spot.paragraph.indent == 6);
        match desk.edit(edit) {
            Err(error) => {
                let why = match error {
                    Error::Passage(PassageError::Several(..)) => {
                        unplaced == Some(Unplaced::Several)
                    }
                    Error::Refused(_) if unplaced == Some(Unplaced::Crossing) => true,
                    _ if unplaced.is_some() => false,
                    Error::NoChange => {
                        normal(wanted_items(&wanted), false)
                            == normal(page_items(&written.text), false)
                    }
                    Error::Refused(ref why) if why.contains("levels a list can have") => deep,
                    Error::Refused(_) => !stands || misused != Misuse::None,
                    Error::Passage(PassageError::Newer(_)) => written.typed.iter().any(|&at| {
                        written.spots[at].is_listed()
                            && plan.touched.iter().any(|&above| above < at)
                    }),
                    _ => false,
                };
                assert!(why, "{error:?} {unplaced:?} {fallen:?} at {named}");
                assert_eq!(desk.state(), before, "{named}");
                refused += 1;
                continue;
            }
            Ok(()) => done += 1,
        }
        assert_eq!(unplaced, None, "{named}");
        assert!(!swallowed, "swallowed at {named}");
        assert!(misused != Misuse::Sure, "misused at {named}");
        let after = desk.state();
        let exact = !plan.reparents;
        let read = desk.read();
        assert_eq!(
            normal(page_items(&read.text), exact),
            normal(wanted_items(&wanted), exact),
            "{named}"
        );
        for (id, formula) in desk.values() {
            assert_eq!(values.get(&id), Some(&formula), "{id} after {named}");
        }
        let now = read.spots;
        let without_id =
            |paragraph: &Paragraph| (paragraph.style, paragraph.indent, paragraph.runs.clone());
        for &at in &outside {
            let was = &written.spots[at].paragraph;
            let kept = now.iter().any(|now| now.paragraph == *was);
            let twin = touched.clone().any(|spot| {
                without_id(&spot.paragraph) == without_id(was)
                    && now.iter().any(|now| now.paragraph == spot.paragraph)
            });
            let needed = now.iter().any(|now| {
                let mut old = was.clone();
                old.indent = now.paragraph.indent;
                now.paragraph == old && reads_otherwise(&after, &now.block, was)
            });
            assert!(kept || twin || needed, "{was:?}\nafter {named}");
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

#[test]
fn any_passages_change_only_their_own_text_and_go_back_exactly() {
    let (mut done, mut refused) = (0, 0);
    for seed in [
        2, 11, 12, 26, 47, 49, 66, 117, 208, 243, 322, 374, 485, 667, 789, 923, 1430, 1542, 1665,
    ] {
        let (more, less) = edited_at_random(seed);
        (done, refused) = (done + more, refused + less);
    }
    assert!(done > 40 && refused > 20, "{done} {refused}");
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

#[test]
fn placed_text_reads_as_parsed_text_and_points_only_to_whole_characters() {
    for text in [
        "Plan\r\n\r\n- Text\r\n",
        "`böse\nwölfe 🚀` und `` `a` ``",
        "> `böse\n> wölfe 🚀`",
        "&copy; `x`",
    ] {
        let placed = markdown::text_items(text);
        let items: Vec<Item> = placed.iter().map(|placed| placed.item.clone()).collect();
        assert_eq!(items, markdown::parse(text));
        for placed in &placed {
            let Item::Line(line) = &placed.item else {
                panic!("a line")
            };
            for (at, ch) in line.text().char_indices() {
                let source = placed.source_of(at);
                let found = source.map(|source| text[source..].chars().next().unwrap());
                let same = found.is_none_or(|found| found == ch || found == '\n' && ch == ' ');
                assert!(same, "{text}: {ch} at {source:?}");
            }
        }
    }
    let code = &markdown::text_items("`böse\nwölfe`")[0];
    assert_eq!(code.source_of("böse w".len()), Some("`böse\nw".len()));
}

#[test]
fn a_passage_with_very_many_changes_keeps_what_stands_between_them() {
    let words = |sign: &str| -> String {
        let words = (0..20_000).map(|at| format!("w{at} {sign} "));
        words.collect()
    };
    let (old, new) = (words("a"), words("bb"));
    let mut sheet = sheet_of(&old);
    sheet.replace(0..old.len(), &new);
    assert_eq!(sheet.text, new);
    let kept = sheet.kept();
    let mut kept = kept.iter();
    assert!(kept.all(|(was, now)| old[was.clone()] == new[*now..now + was.len()]));
}

fn sheet_of(text: &str) -> Sheet {
    let mut sheet = Sheet::added();
    sheet.read = Some(text.into());
    sheet.text = text.into();
    sheet
}

#[test]
fn passages_in_any_order_keep_what_stands_between_them() {
    for seed in 0..400 {
        let mut chance = Chance(seed);
        let signs = ["a", "b", " ", "\n", "ab ", "ä"];
        let text = |chance: &mut Chance, length: usize| -> String {
            (0..length)
                .map(|_| signs[chance.below(signs.len())])
                .collect()
        };
        let old = text(&mut chance, 40);
        let mut sheet = sheet_of(&old);
        for _ in 0..6 {
            let places = sheet.text.char_indices().map(|(at, _)| at);
            let places: Vec<usize> = places.chain([sheet.text.len()]).collect();
            let edge = |chance: &mut Chance| places[chance.below(places.len())];
            let (a, b) = (edge(&mut chance), edge(&mut chance));
            let length = chance.below(8);
            let new = text(&mut chance, length);
            sheet.replace(a.min(b)..a.max(b), &new);
            let kept = sheet.kept();
            for (was, now) in kept.iter() {
                assert_eq!(
                    old[was.clone()],
                    sheet.text[*now..now + was.len()],
                    "{seed}"
                );
            }
            let ends = (old.len()..old.len(), sheet.text.len()..sheet.text.len());
            let given = sheet
                .given
                .iter()
                .map(|given| (given.was.clone(), given.now.clone()));
            given
                .chain([ends])
                .fold((0, 0), |(was, now), (old_part, new_part)| {
                    let above = (&old[was..old_part.start], &sheet.text[now..new_part.start]);
                    assert_eq!(above.0, above.1, "{seed}");
                    (old_part.end, new_part.end)
                });
            let mut between = sheet.changes.iter();
            let mut end = None;
            assert!(between.all(|change| {
                let apart = end.is_none_or(|end| end < change.now.start);
                end = Some(change.now.end);
                apart && change.was.end <= old.len() && change.now.end <= sheet.text.len()
            }));
        }
    }
}
