use serde_json::{Value, json};

use super::{Chance, Flaky, apply, commands, created, new_page};
use crate::markdown::{self, Item, Line};
use crate::{
    ActionId, Actor, BlockId, BlockKind, Created, Mutation, PageId, Paragraph, PersonId,
    SectionEdit, Template, TextMark, TextStyle, Workspace,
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
