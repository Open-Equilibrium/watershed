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

fn as_the_card_tells(change: &ObjectChange) -> Vec<(Vec<String>, Vec<String>)> {
    let units: Vec<u16> = change
        .after
        .iter()
        .flat_map(|text| text.encode_utf16())
        .collect();
    let part = |at: std::ops::Range<usize>| String::from_utf16(&units[at]).unwrap();
    let written = ["[9](liquid://value/shown)", "<liquid://value/shown>"];
    let read = written.map(|link| {
        let (mut text, mut values, mut end) = (String::new(), Vec::new(), 0);
        for value in &change.values_after {
            text.push_str(&part(end..value.start));
            text.push_str(link);
            values.push(part(value.clone()));
            end = value.end;
        }
        text.push_str(&part(end..units.len()));
        let shown = markdown::text_items(&text).into_iter();
        let shown = shown.map(|placed| match placed.item {
            Item::Line(line) => {
                let runs = line.runs.into_iter().map(|(text, marks)| {
                    let is_value = |mark: &TextMark| match mark {
                        TextMark::Link(url) => url == "liquid://value/shown",
                        _ => false,
                    };
                    match marks.iter().any(is_value) {
                        true => VALUE.to_string(),
                        false => text,
                    }
                });
                runs.collect()
            }
            item => format!("{item:?}"),
        });
        (filled(shown), values)
    });
    read.into()
}

fn as_the_page_holds(paragraphs: &[Paragraph]) -> (Vec<String>, Vec<String>) {
    let runs = paragraphs.iter().flat_map(|paragraph| &paragraph.runs);
    let values = runs.flat_map(|run| {
        let shown = run.marks.iter().find_map(|mark| match mark {
            TextMark::Value { shown, .. } => Some(shown.clone()),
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

#[test]
fn a_proposed_text_shows_what_the_page_holds_once_it_is_allowed() {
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
    ];
    let (mut met, mut with_value) = (0, 0);
    for seed in 0..220 {
        let mut chance = Chance(seed);
        let mut desk = Desk::new(
            "Old text.\nTotal \u{fffc} euros.\nEnd.",
            Template::CanSuggest,
        );
        let (version, read) = desk.read();
        let id = ids(&read).remove(0);
        let count = 1 + chance.below(9);
        let new: String = (0..count)
            .map(|_| pieces[chance.below(pieces.len())])
            .collect();
        let new = format!("New {}", new.replace("{id}", &id));
        let paragraph = read.lines().find(|line| line.starts_with("Total")).unwrap();
        let done = match chance.below(2) {
            0 => desk.edit(&version, &[(paragraph, "Gone."), ("Old text.", &new)]),
            _ => desk.edit(&version, &[(paragraph, &new)]),
        };
        let Some(done) = done else {
            continue;
        };
        let proposal = ProposalId::parse(done["proposal"].as_str().unwrap()).unwrap();
        let changes = desk.w.proposed_changes(&proposal).unwrap().changes;
        let after = |change: &&ObjectChange| {
            change
                .after
                .as_ref()
                .is_some_and(|text| text.starts_with("New"))
        };
        let told = as_the_card_tells(changes.iter().find(after).unwrap());
        desk.w
            .approve(&owner(), &Permission::Owner, &proposal)
            .unwrap();
        let Some(paragraphs) = desk.paragraphs() else {
            continue;
        };
        let first = paragraphs
            .iter()
            .position(|known| known.text().starts_with("New"));
        let others = ["Old text.", "Gone.", "End."];
        let mine = paragraphs[first.unwrap()..].iter();
        let mine = mine.take_while(|known| !others.contains(&&*known.text()));
        let holds = as_the_page_holds(&mine.cloned().collect::<Vec<_>>());
        assert!(
            told.contains(&holds),
            "seed {seed}: {new:?} is told as {told:?} and stands as {holds:?}"
        );
        met += 1;
        with_value += usize::from(!holds.1.is_empty());
    }
    assert!(met > 90 && with_value > 15, "{met} {with_value}");
}

#[test]
fn a_value_beside_any_sign_is_read_back_and_leaves_its_block_open_to_edits() {
    let signs = [
        "!", "\\!", "\\", "[", "]", "![", "](", "<", ">", "1.", "1)", "-", "+", "#", "=", "|", "`",
        "*", "_", "~", "~~", "$", "&", "^", ":", "- ", "1. ", "# ", "> ", "[x] ", "--",
    ];
    let mut texts: Vec<String> = Vec::new();
    for sign in signs {
        texts.push(format!("{sign}{VALUE}"));
        texts.push(format!("Wow{sign}{VALUE} fine"));
        texts.push(format!("{VALUE}{sign}"));
        texts.push(format!("{VALUE}{sign} fine"));
        texts.push(format!("{sign}{VALUE}{sign}{VALUE}{sign}"));
    }
    for style in [TextStyle::Paragraph, TextStyle::Bullet, TextStyle::Numbered] {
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
    for text in ["\\$", "$", "$a ", "${", "$}", "$\\$x$ "] {
        let (short, long) = (time(text, 500), time(text, 8_000));
        assert!(long < short * 64., "{text}: {short} {long}");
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
