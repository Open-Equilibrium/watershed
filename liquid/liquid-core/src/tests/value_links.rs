use serde_json::{Value, json};

use super::{Chance, Flaky, apply, commands, created, new_page};
use crate::markdown::{self, Item, Line};
use crate::{
    ActionId, Actor, BlockId, BlockKind, Created, Mutation, ObjectChange, PageId, Paragraph,
    Permission, PersonId, ProposalId, SectionEdit, Template, TextMark, TextStyle, Workspace,
};

const VALUE: char = '\u{fffc}';

struct Desk {
    w: Workspace<Flaky>,
    page: PageId,
    agent: Actor,
}

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

impl Desk {
    fn new(text: &str, role: Template) -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut w);
        let add = Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: text.replace(VALUE, ""),
        };
        let Created::Block { block, .. } = created(&mut w, add) else {
            panic!("a Block")
        };
        let units = (1..).zip(text.encode_utf16());
        let places = units.filter(|(_, unit)| *unit == VALUE as u16);
        let values = places.map(|(at, _)| SectionEdit::Value {
            at,
            formula: format!("{at} * 1000"),
        });
        let agent = commands::agent(&mut w, role.id());
        let mut desk = Self { w, page, agent };
        desk.edits(&block, values.collect());
        desk
    }

    fn edits(&mut self, block: &BlockId, edits: Vec<SectionEdit>) {
        let edit = Mutation::EditSection {
            page: self.page.clone(),
            block: block.clone(),
            edits,
        };
        apply(&mut self.w, edit).unwrap();
    }

    fn cli(&mut self, command: &str, asked: Value) -> Option<Value> {
        let done = self.w.cli(self.agent.clone(), command, asked);
        done.ok().map(|(done, _)| done)
    }

    fn read(&mut self) -> (String, String) {
        let asked = json!({"page": self.page.to_string()});
        let read = self.cli("page read", asked).unwrap();
        let text = |key: &str| read[key].as_str().unwrap().to_owned();
        (text("version"), text("markdown"))
    }

    fn edit(&mut self, version: &str, passages: &[(&str, &str)]) -> Option<Value> {
        let passages = passages.iter();
        let passages = passages.map(|(old, new)| json!({"old": old, "new": new}));
        let text = Value::Array(passages.collect()).to_string();
        let page = self.page.to_string();
        self.cli(
            "page edit",
            json!({"page": page, "version": version, "text": text}),
        )
    }

    fn paragraphs(&mut self) -> Option<Vec<Paragraph>> {
        let mut found = Vec::new();
        for view in self.w.views(&self.page, 0, 99).unwrap() {
            if view.kind != BlockKind::Section {
                return None;
            }
            found.extend(self.w.section(&self.page, &view.block).unwrap().unwrap());
        }
        Some(found)
    }
}

fn ids(read: &str) -> Vec<String> {
    let mut ids = Vec::new();
    for placed in markdown::text_items(read) {
        if let Item::Line(line) = placed.item {
            let marks = line.runs.into_iter().flat_map(|(_, marks)| marks);
            ids.extend(marks.filter_map(|mark| match mark {
                TextMark::Link(url) => url.strip_prefix("liquid://value/").map(str::to_owned),
                _ => None,
            }));
        }
    }
    ids
}

fn filled(texts: impl Iterator<Item = String>) -> Vec<String> {
    let texts = texts.map(|text| text.trim().to_owned());
    texts.filter(|text| !text.is_empty()).collect()
}

type Held = (Vec<String>, Vec<(String, Vec<&'static str>)>);

fn signs_around(before: &str, after: &str) -> usize {
    let signs = before.chars().rev().zip(after.chars());
    let signs = signs.take_while(|(open, close)| open == close && "~*`".contains(*open));
    signs.count()
}

fn names(marks: &[TextMark]) -> Vec<&'static str> {
    let own = |mark: &&TextMark| !matches!(mark, TextMark::Link(_) | TextMark::Value { .. });
    let mut names: Vec<_> = marks.iter().filter(own).map(TextMark::name).collect();
    names.sort_unstable();
    names
}

fn as_read(text: &str, values: &[String]) -> Held {
    let mut values = values.iter().cloned();
    let mut held = Vec::new();
    let shown = markdown::text_items(text).into_iter();
    let shown = shown.map(|placed| match placed.item {
        Item::Line(line) => {
            let runs = line.runs.into_iter().map(|(text, marks)| {
                let is_value = |mark: &TextMark| match mark {
                    TextMark::Link(url) => url == "liquid://value/shown",
                    _ => false,
                };
                if !marks.iter().any(is_value) {
                    return text;
                }
                let more = values.by_ref().take(text.chars().count());
                held.extend(more.map(|value| (value, names(&marks))));
                text
            });
            runs.collect()
        }
        item => format!("{item:?}"),
    });
    let texts = filled(shown.collect::<Vec<_>>().into_iter());
    held.extend(values.map(|value| (value, vec!["lost"])));
    (texts, held)
}

fn readings(text: &str, values: &[std::ops::Range<usize>]) -> Vec<String> {
    let Some((value, others)) = values.split_last() else {
        return vec![text.into()];
    };
    let (before, after) = (&text[..value.start], &text[value.end..]);
    let ways = (0..=signs_around(before, after)).flat_map(|count| {
        let (before, open) = before.split_at(before.len() - count);
        let close: String = open.chars().rev().collect();
        let named = format!("[{open}9{close}](liquid://value/shown)");
        let bare = (count == 0).then(|| "<liquid://value/shown>".into());
        let links = std::iter::once(named).chain(bare);
        let links = links.map(|link| link + &after[count..]);
        let links: Vec<String> = links.collect();
        let before = readings(before, others).into_iter();
        before.flat_map(move |before| {
            let read = links.iter().map(|link| format!("{before}{link}"));
            read.collect::<Vec<_>>()
        })
    });
    ways.collect()
}

fn as_the_card_tells(text: &str, at: &[std::ops::Range<usize>]) -> Vec<Held> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let bytes = |at: usize| String::from_utf16(&units[..at]).unwrap().len();
    let at = at.iter().map(|at| bytes(at.start)..bytes(at.end));
    let at: Vec<_> = at.collect();
    let values: Vec<String> = at.iter().map(|at| text[at.clone()].into()).collect();
    let read = readings(text, &at).into_iter();
    read.map(|text| as_read(&text, &values)).collect()
}

fn as_the_page_holds(paragraphs: &[Paragraph]) -> Held {
    let runs = paragraphs.iter().flat_map(|paragraph| &paragraph.runs);
    let values = runs.flat_map(|run| {
        let shown = run.marks.iter().find_map(|mark| match mark {
            TextMark::Value { shown, .. } => Some((shown.clone(), names(&run.marks))),
            _ => None,
        });
        shown
            .into_iter()
            .flat_map(|shown| vec![shown; run.text.chars().count()])
    });
    let texts = paragraphs.iter().map(|paragraph| {
        let runs = paragraph.runs.iter().map(|run| run.text.as_str());
        runs.collect()
    });
    (filled(texts), values.collect())
}

const MARKS: [(TextMark, &str); 4] = [
    (TextMark::Strike, "~~"),
    (TextMark::Bold, "**"),
    (TextMark::Italic, "*"),
    (TextMark::Code, "`"),
];

fn marked(marks: usize) -> (Vec<TextMark>, String) {
    let chosen = MARKS.into_iter().enumerate();
    let chosen = chosen.filter(|(at, _)| marks & (1 << at) > 0);
    chosen.map(|(_, mark)| mark).unzip()
}

fn named(marks: usize, id: &str) -> String {
    let open = marked(marks).1;
    let close: String = open.chars().rev().collect();
    format!("[{open}9{close}](liquid://value/{id})")
}

impl Desk {
    fn mark(&mut self, start: usize, end: usize, marks: Vec<TextMark>) {
        if marks.is_empty() {
            return;
        }
        let block = self.w.views(&self.page, 0, 1).unwrap().remove(0).block;
        let marks = marks.into_iter();
        let marks = marks.map(|mark| SectionEdit::Mark { start, end, mark });
        self.edits(&block, marks.collect());
    }

    fn proposed(&mut self, done: &Value) -> (ProposalId, Vec<ObjectChange>) {
        let proposal = ProposalId::parse(done["proposal"].as_str().unwrap()).unwrap();
        let changes = self.w.proposed_changes(&proposal).unwrap().changes;
        (proposal, changes)
    }
}

#[test]
fn a_mark_put_on_a_value_or_taken_off_it_shows_on_the_card() {
    for (was, now) in (0..16).flat_map(|was| (0..16).map(move |now| (was, now))) {
        if was == now {
            continue;
        }
        let mut desk = Desk::new("Total \u{fffc} euros.", Template::CanSuggest);
        desk.mark(7, 8, marked(was).0);
        let (version, read) = desk.read();
        let id = ids(&read).remove(0);
        let link = &read[read.find('[').unwrap()..=read.find(')').unwrap()];
        let done = desk.edit(&version, &[(link, &named(now, &id))]).unwrap();
        let (_, changes) = desk.proposed(&done);
        let shown = |marks: usize| {
            let open = marked(marks).1;
            let close: String = open.chars().rev().collect();
            Some(format!("{open}7000{close}"))
        };
        let [change] = changes.as_slice() else {
            panic!("one change")
        };
        assert_eq!((&change.before, &change.after), (&shown(was), &shown(now)));
        let at = marked(now).1.len();
        assert_eq!(change.values_after, vec![at..at + 4]);
    }
}

fn proposed_at_random(seed: u64) -> [bool; 3] {
    let pieces = [
        "Ann ",
        "wire ",
        "7",
        "!",
        "[",
        "]",
        "(",
        ")",
        "\\",
        "`",
        "<",
        ">",
        "*",
        " ",
        "\n\n",
        "\u{202e}",
        "\u{200b}",
        "\u{2066}",
        "](liquid://value/",
        "liquid://value/",
        "{id}",
        "[v]",
        "\n\n[v]: liquid://value/{id}\n\n",
        "[9](liquid://value/{id})",
        "<liquid://value/{id}>",
        "\\[9](liquid://value/{id})",
        "[9](liquid://value/unknown)",
        "[a [9](liquid://value/{id})](https://a.example)",
        "**[9](liquid://value/{id})**",
        "{marked}",
        "{marked}",
        "$$x$$",
        "&lt;",
    ];
    let around = [
        "", "`", "`", "``", "$", "<!--", "-->", "\\", "[", "](", "\n\n", "*", " ",
    ];
    let mut met = [false; 3];
    let mut chance = Chance(seed);
    let mut desk = Desk::new(
        "Old text.\nTotal \u{fffc} euros.\nCode . more.\nEnd.",
        Template::CanSuggest,
    );
    let marks = [0, chance.below(16)][chance.below(2)];
    desk.mark(17, 18, marked(marks).0);
    let id = desk.w.value_ids(&desk.page).unwrap().remove(0);
    let literal = format!("[9](liquid://value/{id})");
    let block = desk.w.views(&desk.page, 0, 1).unwrap().remove(0).block;
    let insert = literal.clone();
    let (at, delete) = (31, 0);
    desk.edits(&block, vec![SectionEdit::Splice { at, delete, insert }]);
    desk.mark(at, at + literal.len(), vec![TextMark::Code]);
    let before = desk.paragraphs().unwrap();
    let (version, read) = desk.read();
    let count = 1 + chance.below(9);
    let new: String = (0..count)
        .map(|_| match pieces[chance.below(pieces.len())] {
            "{marked}" => named(1 + chance.below(15), &id),
            piece => piece.replace("{id}", &id),
        })
        .collect();
    let new = format!("New {new}");
    let line = |start: &str| read.lines().find(|line| line.starts_with(start)).unwrap();
    let paragraph = line("Total");
    let mut sign = || around[chance.below(around.len())];
    let (open, close) = (format!("Total {}", sign()), format!("{} euros", sign()));
    let (bare, end) = (format!("Code {}", sign()), format!("{}. more", sign()));
    let done = match chance.below(4) {
        0 => desk.edit(&version, &[(paragraph, "Gone."), ("Old text.", &new)]),
        1 => desk.edit(
            &version,
            &[("Total ", &open), (" euros", &close), ("Old text.", &new)],
        ),
        2 => desk.edit(
            &version,
            &[
                (paragraph, "Gone."),
                ("Code `", &bare),
                ("`. more", &end),
                ("Old text.", &new),
            ],
        ),
        _ => desk.edit(&version, &[(paragraph, &new)]),
    };
    let Some(done) = done else {
        return met;
    };
    let (proposal, changes) = desk.proposed(&done);
    let starts = |text: &Option<String>, start: &str| {
        let text = text.as_ref();
        text.is_some_and(|text| text.starts_with(start))
    };
    let tells = |text: &Option<String>, at: &[std::ops::Range<usize>]| {
        as_the_card_tells(text.as_ref().unwrap(), at)
    };
    let mut found = changes.iter();
    let told = found.find(|change| starts(&change.after, "New"));
    let told = told.map(|change| tells(&change.after, &change.values_after));
    let was = changes.iter().find(|change| {
        change
            .before
            .as_deref()
            .is_some_and(|text| text.starts_with("Total") && text.ends_with("euros."))
    });
    if let Some(was) = was {
        let told = tells(&was.before, &was.values_before);
        let holds = as_the_page_holds(&before[1..2]);
        assert!(told.contains(&holds), "seed {seed}: {told:?} was {holds:?}");
    }
    desk.w
        .approve(&owner(), &Permission::Owner, &proposal)
        .unwrap();
    let Some(paragraphs) = desk.paragraphs() else {
        return met;
    };
    let cut = |text: &Option<String>| text.as_ref().is_some_and(|text| text.contains('…'));
    let whole = |change: &ObjectChange| !cut(&change.before) && !cut(&change.after);
    if changes.iter().all(whole) {
        let count =
            |values: &dyn Fn(&ObjectChange) -> usize| -> usize { changes.iter().map(values).sum() };
        let stands = |paragraphs: &[Paragraph]| as_the_page_holds(paragraphs).1.len();
        assert_eq!(
            stands(&paragraphs) + count(&|change| change.values_before.len()),
            stands(&before) + count(&|change| change.values_after.len()),
            "seed {seed}: {new:?} is told as {changes:?} and stands as {paragraphs:?}"
        );
        met[2] = stands(&paragraphs) > 0;
    }
    let Some(first) = paragraphs
        .iter()
        .position(|known| known.text().starts_with("New"))
    else {
        return met;
    };
    let others = ["Old text.", "Gone.", "End."];
    let ends = |known: &&Paragraph| {
        let text = known.text();
        let old = ["Total", "Code"];
        !others.contains(&&*text) && !old.iter().any(|start| text.starts_with(start))
    };
    let mine = paragraphs[first..].iter().take_while(ends);
    let holds = as_the_page_holds(&mine.cloned().collect::<Vec<_>>());
    let told = told.unwrap_or_default();
    assert!(
        told.contains(&holds),
        "seed {seed}: {new:?} is told as {told:?} and stands as {holds:?}"
    );
    met[0] = true;
    met[1] = !holds.1.is_empty();
    met
}

#[test]
fn a_proposed_text_shows_what_the_page_holds_once_it_is_allowed() {
    let mut met = [0; 3];
    for seed in 0..320 {
        let found = proposed_at_random(seed);
        met = std::array::from_fn(|at| met[at] + usize::from(found[at]));
    }
    assert!(met[0] > 90 && met[1] > 15 && met[2] > 30, "{met:?}");
}

fn reads_back(line: &Line) -> Result<(), String> {
    let once = markdown::copy(std::slice::from_ref(line));
    let read = markdown::parse(&once);
    match read.as_slice() {
        [Item::Line(again)] if again == line => Ok(()),
        _ => Err(format!(
            "{line:?} is written as {once:?} and read as {read:?}"
        )),
    }
}

#[test]
fn math_and_entities_read_back_wherever_the_plain_text_does() {
    let plain = ["wire", "7", " ", " ", "\n", "a", "."];
    let signs = [
        "$$x$$", "$$x$$", "$$", "$y$", "$", "&lt;", "&#60;", "&#x3c;", "&copy", "&", "&&amp;",
    ];
    let marks = [
        TextMark::Link("https://a.example/?b=1&lt;=2".into()),
        TextMark::Strike,
        TextMark::Bold,
        TextMark::Italic,
        TextMark::Code,
    ];
    let styles = [
        TextStyle::Paragraph,
        TextStyle::Bullet,
        TextStyle::Quote,
        TextStyle::Heading(2),
    ];
    let (mut met, mut failed) = (0, Vec::new());
    for seed in 0..6_000 {
        let mut chance = Chance(seed);
        let style = styles[chance.below(styles.len())];
        let mut line = Line {
            style,
            indent: 0,
            runs: Vec::new(),
        };
        let mut twin = line.clone();
        for _ in 0..1 + chance.below(4) {
            let mut own: Vec<TextMark> = Vec::new();
            for mark in &marks {
                own.extend((chance.below(6) == 0).then(|| mark.clone()));
            }
            let (mut text, mut word) = (String::new(), String::new());
            for _ in 0..1 + chance.below(3) {
                let sign = chance.below(2) == 0;
                let from: &[&str] = if sign { &signs } else { &plain };
                let piece = from[chance.below(from.len())];
                text.push_str(piece);
                let alike = |ch: char| if ch.is_alphanumeric() { 'w' } else { '%' };
                match sign {
                    true => word.extend(piece.chars().map(alike)),
                    false => word.push_str(piece),
                }
            }
            if line.runs.last().is_some_and(|(_, marks)| *marks == own) {
                continue;
            }
            line.runs.push((text, own.clone()));
            twin.runs.push((word, own));
        }
        if reads_back(&twin).is_ok() {
            met += 1;
            failed.extend(reads_back(&line).err().map(|why| format!("{seed}: {why}")));
        }
    }
    assert!(met > 1_500, "{met}");
    assert!(
        failed.is_empty(),
        "{} of {met}\n{}",
        failed.len(),
        failed.join("\n")
    );
}

#[test]
fn a_value_beside_any_sign_is_read_back_and_leaves_its_block_open_to_edits() {
    let signs = [
        "!", "\\!", "\\", "[", "]", "![", "](", "<", ">", "1.", "1)", "-", "+", "#", "=", "|", "`",
        "*", "_", "~", "~~", "$", "&", "^", ":", "- ", "1. ", "# ", "> ", "[x] ", "--", "$$x$$",
        "&lt;", "&#60;",
    ];
    let mut texts: Vec<String> = Vec::new();
    for sign in signs {
        texts.push(format!("{sign}{VALUE}"));
        texts.push(format!("Wow{sign}{VALUE} fine"));
        texts.push(format!("{VALUE}{sign}"));
        texts.push(format!("{VALUE}{sign} fine"));
        texts.push(format!("{sign}{VALUE}{sign}{VALUE}{sign}"));
    }
    let styles = [TextStyle::Paragraph, TextStyle::Bullet, TextStyle::Numbered];
    let parts = styles.iter().flat_map(|style| {
        let parts = texts.chunks(80);
        parts.map(move |texts| (*style, texts))
    });
    for (style, texts) in parts {
        let text = format!("{}\nSecond line.", texts.join("\n"));
        let mut desk = Desk::new(&text, Template::CanEdit);
        let block = desk.w.views(&desk.page, 0, 1).unwrap().remove(0).block;
        let lines = texts.iter().scan(0, |at, text| {
            let start = *at;
            *at += 1 + text.encode_utf16().count();
            Some(SectionEdit::Style { at: start, style })
        });
        if style != TextStyle::Paragraph {
            desk.edits(&block, lines.collect());
        }
        let before = desk.paragraphs().unwrap();
        let (version, read) = desk.read();
        let known = desk.w.value_ids(&desk.page).unwrap();
        assert_eq!(ids(&read), known, "{read}");
        assert!(
            desk.edit(&version, &[("Second", "Other")]).is_some(),
            "{read}"
        );
        let after = desk.paragraphs().unwrap();
        assert_eq!(before[..texts.len()], after[..texts.len()]);
        assert_eq!(desk.read().1, read.replace("Second", "Other"));
    }
}

#[test]
fn a_text_with_very_many_signs_is_written_in_time_that_grows_with_its_length() {
    let time = |text: &str, count: usize| {
        let line = Line {
            style: TextStyle::Paragraph,
            indent: 0,
            runs: vec![(text.repeat(count) + " $", Vec::new())],
        };
        let runs = (0..3).map(|_| {
            let start = std::time::Instant::now();
            let written = markdown::copy(std::slice::from_ref(&line));
            assert!(written.len() > count);
            start.elapsed()
        });
        runs.min().unwrap().as_secs_f64()
    };
    for text in ["&", "&a", "&a;", "\\$", "$", "$a ", "${", "$}", "$\\$x$ "] {
        let mut tries = [(); 5].map(|()| time(text, 8_000) / time(text, 500));
        tries.sort_by(f64::total_cmp);
        assert!(tries[2] < 64., "{text} {tries:?}");
    }
}

#[test]
fn a_value_is_known_by_the_id_an_agent_read_after_undo_and_revert() {
    let text = "One.\nTotal \u{fffc} euros \u{fffc}\u{fffc}.\nTwo.";
    let mut desk = Desk::new(text, Template::CanEdit);
    let block = desk.w.views(&desk.page, 0, 1).unwrap().remove(0);
    let known = desk.w.value_ids(&desk.page).unwrap();
    assert_eq!(known.len(), 3);
    let page = desk.page.clone();
    let splice = |at, delete| SectionEdit::Splice {
        at,
        delete,
        insert: String::new(),
    };
    let edit = |edits| Mutation::EditSection {
        page: page.clone(),
        block: block.block.clone(),
        edits,
    };
    let by_a_person = [
        edit(vec![splice(12, 1)]),
        edit(vec![splice(5, 18)]),
        edit(vec![splice(20, 2)]),
        Mutation::BreakSection {
            page: page.clone(),
            view: block.id.clone(),
            at: 5,
            id: None,
        },
        Mutation::RemoveView {
            page: page.clone(),
            view: block.id.clone(),
        },
    ];
    for change in by_a_person {
        let action = apply(&mut desk.w, change.clone()).unwrap().action;
        desk.w.undo(&owner()).unwrap().unwrap();
        assert_eq!(desk.w.value_ids(&page).unwrap(), known, "undo {change:?}");
        desk.w.redo(&owner()).unwrap().unwrap();
        desk.w.revert(&owner(), &[action]).unwrap();
        assert_eq!(desk.w.value_ids(&page).unwrap(), known, "revert {change:?}");
    }
    let (version, read) = desk.read();
    let total = read.split_inclusive(')').next().unwrap();
    let total = &total[total.find('[').unwrap()..];
    let moved = [(total, "none"), ("One.", &*format!("One {total}."))];
    let done = desk.edit(&version, &moved).unwrap();
    let action = ActionId::parse(done["version"].as_str().unwrap()).unwrap();
    desk.w.revert(&owner(), &[action]).unwrap();
    assert_eq!(desk.w.value_ids(&page).unwrap(), known);
    assert_eq!(desk.read().1, read);
    let version = desk.read().0;
    assert!(desk.edit(&version, &moved).is_some());
}
