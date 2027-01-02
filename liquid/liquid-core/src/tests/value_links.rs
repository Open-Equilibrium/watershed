use serde_json::{Value, json};

use super::changes::{letters, remove_view};
use super::{Chance, Flaky, apply, commands, created, new_page, started};
use crate::markdown::{self, Item, Line};
use crate::{
    ActionId, Actor, BlockId, BlockKind, Created, Mutation, PageId, Paragraph, Permission,
    PersonId, SectionEdit, Template, TextMark, TextStyle, Workspace,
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
        let (mut w, _, page) = started::<Flaky>();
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
            callout: None,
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
fn a_value_is_known_by_the_id_an_agent_read_after_undo_and_revert() {
    let text = "One.\nTotal \u{fffc} euros \u{fffc}\u{fffc}.\nTwo.";
    let mut desk = Desk::new(text, Template::CanEdit);
    let block = desk.w.views(&desk.page, 0, 1).unwrap().remove(0);
    let known = desk.w.value_ids(&desk.page).unwrap();
    assert_eq!(known.len(), 3);
    let page = desk.page.clone();
    let splice = |at, delete| letters(at, delete, "");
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
        remove_view(&page, &block.id),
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

#[test]
fn page_and_date_mentions_follow_titles_but_custom_words_stay() {
    let mut desk = Desk::new(&format!("Visit {VALUE}"), Template::CanEdit);
    let (_, page) = new_page(&mut desk.w);
    let url = format!("liquid://page/{page}");
    let day = "[2027-01-01](liquid://date/2027-01-01)";
    let text = format!("[Lisbon]({url}) and [home]({url}) on {day}");
    let version = desk.read().0;
    desk.edit(&version, &[("Visit", &text)]).unwrap();
    let stored = desk.paragraphs().unwrap();
    let raw: String = stored[0].runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(raw, format!("{VALUE} and home on {VALUE} {VALUE}"));
    apply(
        &mut desk.w,
        Mutation::RenamePage {
            page: page.clone(),
            title: "Porto".into(),
        },
    )
    .unwrap();
    let (version, read) = desk.read();
    assert!(read.contains(&text.replace("Lisbon", "Porto")), "{read}");
    desk.edit(&version, &[(" and ", " or ")]).unwrap();
    let export = desk.w.export_markdown(&desk.page, false).unwrap();
    assert!(
        export.files[0]
            .text
            .contains("[Porto](Porto.md) or [home](Porto.md) on 2027-01-01"),
        "{:?}",
        export.files[0].text
    );
    let hits = |desk: &mut Desk| desk.w.search("home", crate::Found::Text, 10).unwrap();
    assert!(hits(&mut desk)[0].text.contains("Porto or home"));
    assert!(
        desk.w
            .search("Page", crate::Found::Text, 1)
            .unwrap()
            .is_empty()
    );
    let search = |desk: &mut Desk| desk.cli("pages", json!({"search": "home"})).unwrap();
    assert!(
        search(&mut desk)["pages"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Porto")
    );
    assert_eq!(
        desk.w.search("Porto", crate::Found::Page, 1).unwrap()[0].id,
        page.to_string()
    );
    let role = commands::role(&mut desk.w, vec![crate::Target::Page(desk.page.clone())]);
    desk.agent = commands::agent(&mut desk.w, role);
    let read = desk.read().1;
    assert!(
        read.contains("[hidden](liquid://value/")
            && read.contains(" or [home]")
            && !read.contains("Porto"),
        "{read}"
    );
    let found = search(&mut desk);
    assert!(found["pages"][0]["text"].as_str().unwrap().contains("home"));
    assert!(!found.to_string().contains("Porto"));
    assert_eq!(
        desk.cli("pages", json!({"search": "Porto"})).unwrap()["pages"],
        json!([])
    );
    apply(&mut desk.w, Mutation::DeletePage { page }).unwrap();
    assert!(!hits(&mut desk)[0].text.contains("Porto"));
}

#[test]
fn mention_undo_keeps_the_sentence() {
    let mut desk = Desk::new(&format!("{VALUE}"), Template::CanEdit);
    let block = desk.w.views(&desk.page, 0, 1).unwrap()[0].block.clone();
    desk.edits(
        &block,
        vec![SectionEdit::Splice {
            at: 2,
            delete: 0,
            insert: "meet ".into(),
        }],
    );
    desk.edits(
        &block,
        vec![SectionEdit::Insert {
            at: 7,
            text: VALUE.into(),
            marks: vec![TextMark::mention("date:2027-01-01".into())],
        }],
    );
    desk.w.undo(&owner()).unwrap().unwrap();
    assert!(desk.read().1.contains("meet"));
}

#[test]
fn mention_excerpt_shows_the_day_and_no_private_title() {
    let mut desk = Desk::new(&format!("Due {VALUE}"), Template::CanEdit);
    let (_, page) = new_page(&mut desk.w);
    let version = desk.read().0;
    desk.edit(
        &version,
        &[(
            "Due",
            &format!("[Lisbon](liquid://page/{page}) on [2027-01-01](liquid://date/2027-01-01)"),
        )],
    )
    .unwrap();
    let excerpt = desk.w.page_excerpt(&desk.page).unwrap().unwrap();
    assert!(excerpt.starts_with("Page on 2027-01-01"), "{excerpt}");
    let version = desk.read().0;
    let done = desk
        .edit(
            &version,
            &[(
                "[2027-01-01](liquid://date/2027-01-01)",
                "[2027-01-02](liquid://date/2027-01-02)",
            )],
        )
        .unwrap();
    let action = ActionId::parse(done["action"].as_str().unwrap()).unwrap();
    let changes = desk.w.changes(&[action]).unwrap();
    assert!(
        changes.iter().any(|change| change
            .after
            .as_deref()
            .is_some_and(|text| text.contains("Page on 2027-01-02"))),
        "{changes:?}"
    );
}

#[test]
fn mention_outside_a_role_survives_a_rewrite() {
    let mut desk = Desk::new(&format!("See for prices {VALUE}"), Template::CanEdit);
    let (_, page) = new_page(&mut desk.w);
    let version = desk.read().0;
    let link = format!("[Lisbon](liquid://page/{page})").repeat(2);
    desk.edit(&version, &[("See", &format!("See {link}"))])
        .unwrap();
    let setup = crate::RoleSetup {
        name: "Writer".into(),
        grants: vec![crate::Grant {
            target: crate::Target::Page(desk.page.clone()),
            allows: crate::Allows {
                read: true,
                apply: true,
                ..Default::default()
            },
        }],
        sensitive: vec![],
    };
    let Created::Role(role) = created(&mut desk.w, Mutation::CreateRole { setup }) else {
        panic!()
    };
    desk.agent = commands::agent_in(&mut desk.w, "limited", role);
    let (version, read) = desk.read();
    assert!(!read.contains("[Lisbon]") && !read.contains(page.as_str()));
    let secret = read
        .split_once("See ")
        .unwrap()
        .1
        .split_once(" for prices")
        .unwrap()
        .0;
    assert!(secret.contains("hidden"));
    let done = desk
        .edit(
            &version,
            &[(
                &format!("See {secret} for prices"),
                &format!("For prices see {secret}"),
            )],
        )
        .unwrap();
    let now = desk
        .w
        .page_markdown(&Permission::Owner, &desk.page)
        .unwrap()
        .0;
    assert!(
        now.contains(&format!("For prices see {link}")),
        "{read} -> {now}, {done}"
    );
}

#[test]
fn mention_labels_can_be_repeated_or_edited_in_parts() {
    let mut desk = Desk::new(&format!("See {VALUE}"), Template::CanEdit);
    let (_, page) = new_page(&mut desk.w);
    let link = format!("[Lisbon](liquid://page/{page})");
    for (old, new) in [
        ("See", format!("{link}{link}")),
        (")[Lis", ")[Tris".into()),
        ("[Tris", "[Lis".into()),
    ] {
        let version = desk.read().0;
        desk.edit(&version, &[(old, &new)]).unwrap();
    }
    let raw: String = desk.paragraphs().unwrap()[0]
        .runs
        .iter()
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(raw, format!("{VALUE}{VALUE} {VALUE}"));
}

#[test]
fn mention_clipboard_keeps_adjacent_days() {
    let line = Line {
        style: TextStyle::Paragraph,
        indent: 0,
        callout: None,
        runs: vec![(
            format!("{VALUE}{VALUE}"),
            vec![TextMark::mention("date:2027-01-01".into())],
        )],
    };
    let (shown, own) = markdown::clipboard(vec![Item::Line(line)]);
    assert_eq!(shown, "2027-01-012027-01-01\n");
    let items = markdown::paste(&own, true);
    let Item::Line(back) = &items[0] else {
        panic!()
    };
    assert_eq!(back.text(), format!("{VALUE}{VALUE}"));
}

#[test]
fn writing_an_agent_name_is_inert_and_exports_only_the_name() {
    let mut desk = Desk::new(&format!("Visit {VALUE}"), Template::CanEdit);
    let name = "[Price updater](liquid://agent/desk/builder)";
    let version = desk.read().0;
    desk.edit(&version, &[("Visit", name)]).unwrap();
    assert_eq!(
        desk.paragraphs().unwrap()[0].runs[0].text,
        VALUE.to_string()
    );
    assert!(desk.w.starts().unwrap().is_empty());
    let (version, read) = desk.read();
    assert!(read.contains(name));
    desk.edit(&version, &[(name, &format!("Ask {name}"))])
        .unwrap();
    assert!(desk.read().1.contains(&format!("Ask {name}")));
    let run = desk.paragraphs().unwrap()[0].runs[1].clone();
    let line = Line {
        style: TextStyle::Paragraph,
        indent: 0,
        callout: None,
        runs: vec![(run.text, run.marks.clone())],
    };
    let (shown, own) = markdown::clipboard(vec![Item::Line(line)]);
    assert_eq!(shown, "Price updater\n");
    let Item::Line(back) = &markdown::paste(&own, true)[0] else {
        panic!()
    };
    assert_eq!(back.text(), VALUE.to_string());
    assert_ne!(back.runs[0].1, run.marks);
    assert_eq!(
        crate::text_mention::in_marks(&back.runs[0].1).unwrap().1,
        "Price updater"
    );
    let export = desk.w.export_markdown(&desk.page, false).unwrap();
    let text = &export.files[0].text;
    assert!(
        text.contains("Price updater") && !text.contains("liquid://agent") && !text.contains('@'),
        "{text}"
    );
}
