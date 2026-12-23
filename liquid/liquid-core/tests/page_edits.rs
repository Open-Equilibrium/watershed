#![allow(clippy::unwrap_used)]

mod common;

use std::ops::Range;

use automerge::AutoCommit;
use common::*;
use liquid_channel::Failure;
use liquid_core::{
    ActionId, Actor, Allows, BlockKind, Cell, Document, Error, FieldKind, Found, Grant,
    MarkdownFile, MemoryStore, Mutation, PageId, Paragraph, PassageError, Permission, ProposalId,
    SectionEdit, Sensitive, Store, Target, Template, TextMark, TextStyle, Write,
};
use serde_json::{Value, json};

const PLAN: &str = "\
We launch in **three** countries, says [the budget](liquid://page/0123456789abcdef0123456789abcdef).

## Tasks

- Print the *flyer*
  - Ask Jonas
- [ ] Order 5 boxes

Every box costs 3 euros.

> Slow is smooth.
> 
> Smooth is fast.

```js
let boxes = 5;
```

Last words.
";

struct Desk {
    w: Workspace,
    page: PageId,
    agent: Actor,
}

impl Desk {
    fn new(text: &str, role: Template) -> Self {
        let (mut w, area, _) = private_page("Other");
        let files = vec![MarkdownFile {
            path: "Plan.md".into(),
            text: text.into(),
        }];
        let import = Mutation::ImportMarkdown {
            area,
            parent: None,
            files,
            images: Vec::new(),
        };
        let liquid_core::Created::Page(page) = created(&mut w, import) else {
            panic!("a Page")
        };
        let agent = scribe(&mut w, role);
        Self { w, page, agent }
    }

    fn read(&mut self) -> (String, String) {
        let asked = json!({"page": self.page.to_string()});
        let (read, _) = self.w.cli(self.agent.clone(), "page read", asked).unwrap();
        let text = |key: &str| read[key].as_str().unwrap().to_owned();
        (text("version"), text("markdown"))
    }

    fn edit(&mut self, version: &str, passages: &[(&str, &str)]) -> Result<Value, Failure> {
        let passages = passages
            .iter()
            .map(|(old, new)| json!({"old": old, "new": new}));
        let asked = json!({
            "page": self.page.to_string(),
            "version": version,
            "text": Value::Array(passages.collect()).to_string(),
        });
        let done = self.w.cli(self.agent.clone(), "page edit", asked);
        done.map(|(done, _)| done)
    }

    fn sections(&mut self) -> Vec<liquid_core::BlockId> {
        let views = self.w.views(&self.page, 0, 100).unwrap().into_iter();
        let sections = views.filter(|view| view.kind == BlockKind::Section);
        sections.map(|view| view.block).collect()
    }

    fn calculates(&mut self, sign: char, formula: &str) {
        for block in self.sections() {
            let section = self.w.section(&self.page, &block).unwrap().unwrap();
            let units = section.iter().flat_map(|paragraph| {
                let runs = paragraph.runs.iter().map(|run| run.text.as_str());
                let text: String = std::iter::once("\n").chain(runs).collect();
                text.encode_utf16().collect::<Vec<_>>()
            });
            let places = (0..)
                .zip(units)
                .filter(|(_, unit)| *unit == sign as u16)
                .map(|(at, _)| at);
            for at in places.collect::<Vec<usize>>() {
                let gone = splice(&self.page, &block, at, 1, "");
                apply(&mut self.w, gone).unwrap();
                let formula = formula.to_owned();
                self.edits(&block, vec![SectionEdit::Value { at, formula }]);
            }
        }
    }

    fn edits(&mut self, block: &liquid_core::BlockId, edits: Vec<SectionEdit>) {
        let edit = Mutation::EditSection {
            page: self.page.clone(),
            block: block.clone(),
            edits,
        };
        apply(&mut self.w, edit).unwrap();
    }

    fn types(&mut self, before: &str, typed: &str) {
        for block in self.sections() {
            let paragraphs = self.w.section(&self.page, &block).unwrap().unwrap();
            let mut at = 0;
            for paragraph in paragraphs {
                let text = paragraph.text();
                if let Some(found) = text.find(before) {
                    let place = at + 1 + text[..found].encode_utf16().count();
                    let edit = splice(&self.page, &block, place, 0, typed);
                    apply(&mut self.w, edit).unwrap();
                    return;
                }
                at += 1 + text.encode_utf16().count();
            }
        }
        panic!("no text {before}");
    }
}

#[test]
fn a_page_reads_after_each_edit_as_if_only_the_passage_had_been_replaced() {
    let cases = [
        ("three", "four"),
        ("**three** countries", "*three* cities"),
        ("We launch", "Next year we 🚀 launch"),
        ("flyer*\n", "flyer* and the poster\n"),
        ("- [ ] Order", "- [x] Order"),
        ("## Tasks", "### Open tasks"),
        ("  - Ask Jonas\n", ""),
        ("  - Ask Jonas\n", "  - Ask Jonas\n  - Ask Mara\n"),
        ("Every box costs 3 euros.\n\n", ""),
        (
            "costs 3 euros.",
            "costs 3 euros.\n\nThat is a **lot**.\n\n1. Ask\n2. Wait",
        ),
        ("says [the budget]", "says Mara in [the plan]"),
        ("let boxes = 5;", "let boxes = 6;\nlet left = \"`\";"),
        ("```js", "```ts"),
        ("Last words.", "Last words.\n\n```sh\nls\n```\n\nReally."),
        ("Every box", "```sh\nls\n```\n\nEvery box"),
        ("Smooth is fast.", "Fast is fun."),
        ("Last words.", "First words."),
        ("We launch", "```sh\nls\n```\n\nWe launch"),
        ("Every box costs 3 euros.", "One.\n\n```sh\nls\n```\n\nTwo."),
        ("Every box costs 3 euros.\n\n", "```sh\nls\n```\n\n"),
    ];
    for (old, new) in cases {
        let mut desk = Desk::new(PLAN, Template::CanEdit);
        let (version, before) = desk.read();
        assert!(before.contains(old), "{old} in {before}");
        let done = desk
            .edit(&version, &[(old, new)])
            .unwrap_or_else(|failure| panic!("{old}: {failure:?}"));
        assert_eq!(desk.read().1, before.replacen(old, new, 1), "{old}");
        let edited = ActionId::parse(done["version"].as_str().unwrap()).unwrap();
        desk.w.revert(&owner(), &[edited]).unwrap();
        assert_eq!(desk.read().1, before, "{old}");
    }
}

#[test]
fn a_first_paragraph_goes_and_text_without_a_place_goes_to_the_end() {
    let mut desk = Desk::new("One\n\nTwo\n\nThree", Template::CanEdit);
    let (version, _) = desk.read();
    let passages = [("One\n\n", ""), ("", "Four\n\n- Five")];
    desk.edit(&version, &passages).unwrap();
    assert_eq!(desk.read().1, "# Plan\n\nTwo\n\nThree\n\nFour\n\n- Five\n");
    let block = desk.sections().remove(0);
    let blank = Mutation::EditSection {
        page: desk.page.clone(),
        block,
        edits: vec![SectionEdit::Append {
            style: TextStyle::Paragraph,
        }],
    };
    apply(&mut desk.w, blank).unwrap();
    let (version, before) = desk.read();
    desk.edit(&version, &[("", "Six\n\n- Seven")]).unwrap();
    assert_eq!(desk.read().1, format!("{before}\nSix\n\n- Seven\n"));
    assert_eq!(paragraphs(&mut desk).len(), 6);

    let mut empty = Desk::new("", Template::CanEdit);
    let (version, _) = empty.read();
    let text = "Hello\n\n| A |\n| --- |\n| 1 |";
    empty.edit(&version, &[("", text)]).unwrap();
    assert_eq!(empty.read().1, format!("# Plan\n\n{text}\n"));
    assert_eq!(empty.w.search("Hello", Found::Text, 9).unwrap().len(), 1);
    assert_eq!(empty.w.search("1", Found::Row, 9).unwrap().len(), 1);
}

#[test]
fn an_edit_leaves_the_paragraph_and_every_other_block_in_place() {
    let mut desk = Desk::new(PLAN, Template::CanEdit);
    let page = desk.page.clone();
    let (table, _) = table(&mut desk.w, &page, "Costs");
    let ids = |desk: &mut Desk| {
        let views = desk.w.views(&desk.page, 0, 100).unwrap();
        let first = desk.sections().remove(0);
        let section = desk.w.section(&desk.page, &first).unwrap().unwrap();
        let paragraphs = section.into_iter().map(|paragraph| paragraph.id);
        (views, paragraphs.collect::<Vec<_>>())
    };
    let before = ids(&mut desk);
    let (version, _) = desk.read();
    let passages = [("three", "four"), ("Ask Jonas", "Ask Mara"), ("= 5", "= 6")];
    let actions = desk.w.history(None, 100).unwrap().len();
    let done = desk.edit(&version, &passages).unwrap();
    assert_eq!(ids(&mut desk), before);
    assert!(desk.w.database(&table).unwrap().is_some());
    assert_eq!(desk.w.history(None, 100).unwrap().len(), actions + 1);
    assert_eq!(done["version"], json!(desk.read().0));
    assert_eq!(entries(&mut desk.w)[0].title, "Edited text on “Plan”");
    let marked = desk.w.review_marks(&page).unwrap().blocks;
    assert_eq!(marked.len(), 2);
}

#[test]
fn a_row_gets_its_first_text_from_an_agent() {
    let mut desk = Desk::new("", Template::CanEdit);
    let page = desk.page.clone();
    let (tasks, _) = table(&mut desk.w, &page, "Tasks");
    let task = row(&mut desk.w, &tasks);
    desk.page = desk.w.row_page(&tasks, &task).unwrap();
    let (version, before) = desk.read();
    let done = desk.edit(&version, &[("", "Call Mara")]).unwrap();
    assert_eq!(
        desk.read().1,
        format!("{}\n\nCall Mara\n", before.trim_end_matches("\n"))
    );
    let version = done["version"].as_str().unwrap();
    desk.edit(version, &[("Mara", "Jonas")]).unwrap();
    assert!(desk.read().1.ends_with("Call Jonas\n"));
}

#[test]
fn newer_typing_of_a_person_is_never_overwritten() {
    let mut desk = Desk::new(PLAN, Template::CanEdit);
    let (version, _) = desk.read();
    desk.types("countries", "small ");
    let (_, typed) = desk.read();
    let refused = desk.edit(&version, &[("Last", "Final"), ("three", "four")]);
    assert_eq!(refused.unwrap_err().code, "conflict");
    assert_eq!(desk.read().1, typed);
    desk.edit(&version, &[("Last", "Final")]).unwrap();
    assert_eq!(desk.read().1, typed.replace("Last", "Final"));
    let (version, _) = desk.read();
    desk.edit(&version, &[("three", "four"), ("four", "five")])
        .unwrap();
    assert!(desk.read().1.contains("**five** small countries"));
}

#[test]
fn a_passage_that_does_not_fit_exactly_changes_nothing() {
    let mut desk = Desk::new(PLAN, Template::CanEdit);
    let page = desk.page.clone();
    let (version, before) = desk.read();
    let many = vec![("Last", "Final"); 101];
    let cases: [(&[(&str, &str)], &str); 8] = [
        (&[("Last", "Final"), ("nowhere", "")], "not_found"),
        (&[("# Plan", "# Idea")], "refused"),
        (&[("is", "was")], "ambiguous"),
        (&[("fast.\n\n```js", "")], "refused"),
        (&[("```js\nlet boxes = 5;\n```", "Text")], "refused"),
        (&[("three", "three")], "no_change"),
        (&[], "no_change"),
        (&many, "limit"),
    ];
    for (passages, code) in cases {
        let failure = desk.edit(&version, passages).unwrap_err();
        assert_eq!(failure.code, code, "{passages:?}: {}", failure.error);
        assert_eq!(desk.read().1, before);
    }
    let unknown = "0123456789abcdef0123456789abcdef";
    let failure = desk.edit(unknown, &[("Last", "Final")]).unwrap_err();
    assert_eq!(failure.code, "conflict");
    for text in ["", "{}", "[{\"old\": \"a\"}]"] {
        let asked = json!({"page": page.to_string(), "version": version, "text": text});
        let failure = desk.w.cli(desk.agent.clone(), "page edit", asked);
        assert_eq!(failure.unwrap_err().code, "usage", "{text}");
    }
}

#[test]
fn a_calculated_value_is_named_by_its_link_and_its_text_is_only_text() {
    let (mut desk, pay) = payroll(true);
    let (version, before) = desk.read();
    let total = link(&before, 0);
    assert!(
        before.contains(&format!("Total {total} euros in all.")),
        "{before}"
    );
    assert!(total.starts_with("[4711]("), "{total}");
    let around = [("Total ", "Sum: "), (" euros in all", " francs")];
    let done = desk.edit(&version, &around).unwrap();
    assert!(done.get("removed").is_none(), "{done}");
    let (version, read) = desk.read();
    assert_eq!(read, format!("# Plan\n\nSum: {total} francs.\n"));
    pay(&mut desk, 5000.);
    assert_eq!(desk.read().1, read.replace("4711", "5000"));
    let other = total.replace("4711", "about 3");
    let typed = [(
        &*read[8..].replace("4711", "5000"),
        &*format!("4711 or {other}"),
    )];
    let done = desk.edit(&version, &typed).unwrap();
    assert!(done.get("removed").is_none(), "{done}");
    let (version, read) = desk.read();
    let total = total.replace("4711", "5000");
    assert_eq!(read, format!("# Plan\n\n4711 or {total}\n"));
    let done = desk.edit(&version, &[(&*total, "5000")]).unwrap();
    assert_eq!(done["removed"], json!("1 calculated value"));
    assert_eq!(desk.read().1, "# Plan\n\n4711 or 5000\n");
    pay(&mut desk, 6000.);
    assert_eq!(desk.read().1, "# Plan\n\n4711 or 5000\n");
}

#[test]
fn an_agent_that_can_suggest_proposes_the_edit_and_a_later_change_of_the_text_refuses_it() {
    let mut desk = Desk::new(PLAN, Template::CanSuggest);
    let (version, before) = desk.read();
    let [three, last] = [("three", "four"), ("Last words", "The end")].map(|passage| {
        let done = desk.edit(&version, &[passage]).unwrap();
        ProposalId::parse(done["proposal"].as_str().unwrap()).unwrap()
    });
    assert_eq!(desk.read().1, before);
    let changes = desk.w.proposed_changes(&three).unwrap().changes;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].before.as_deref(), Some("three"));
    assert_eq!(changes[0].after.as_deref(), Some("four"));
    desk.types("Last words", "My ");
    let mut allow = |id: &ProposalId| desk.w.approve(&owner(), &Permission::Owner, id);
    let refused = allow(&last).unwrap_err();
    let newer = PassageError::Newer("Last words".into());
    assert!(matches!(refused, Error::Passage(why) if why == newer));
    allow(&three).unwrap();
    let after = desk.read().1;
    assert!(after.contains("**four**") && after.contains("My Last words."));
}

#[test]
fn a_proposed_text_shows_what_differs_even_far_in_or_only_in_spaces() {
    let long = "word ".repeat(100);
    let far = format!("{}{}b", "x".repeat(300), " ".repeat(50));
    let text = format!("One two.\n\nA  b\u{3000}c.\n\n{far}\n\n{long}end.");
    let mut desk = Desk::new(&text, Template::CanSuggest);
    let (version, _) = desk.read();
    let (old, new) = (format!("{long}end."), format!("{long}start."));
    let cut = far.trim_end_matches('b').to_owned();
    let tail = |end: &str| format!("…{}{end}.", "word ".repeat(8));
    let cases = [
        ("One two", "One\n\ntwo", "One␣two".into(), "One↵↵two".into()),
        (" two", "\n\ntwo", "␣two".into(), "↵↵two".into()),
        ("One two", "One\ttwo", "One␣two".into(), "One⇥two".into()),
        (
            "One two",
            "One\u{a0}two",
            "One␣two".into(),
            "One⍽two".into(),
        ),
        (
            "One two",
            "One\u{2003}two",
            "One␣two".into(),
            "One\\u{2003}two".into(),
        ),
        ("A  b", "A\u{a0} b", "A␣␣b".into(), "A⍽␣b".into()),
        ("\u{3000}", " ", "\\u{3000}".into(), "␣".into()),
        (&*old, &*new, tail("end"), tail("start")),
        (
            &*far,
            &*cut,
            format!("…{}b", "␣".repeat(40)),
            format!("…{}", "␣".repeat(40)),
        ),
    ];
    for (old, new, before, after) in cases {
        let done = desk.edit(&version, &[(old, new)]).unwrap();
        let id = ProposalId::parse(done["proposal"].as_str().unwrap()).unwrap();
        let change = desk.w.proposed_changes(&id).unwrap().changes.remove(0);
        let shown = (change.before.unwrap(), change.after.unwrap());
        assert_eq!(shown, (before, after));
    }
}

fn payroll(role_reads_it: bool) -> (Desk, impl Fn(&mut Desk, f64)) {
    payroll_in("Total @ euros in all.", role_reads_it)
}

fn payroll_in(text: &str, role_reads_it: bool) -> (Desk, impl Fn(&mut Desk, f64)) {
    let mut desk = Desk::new(text, Template::CanEdit);
    let secrets = area(&mut desk.w, "Secrets");
    let table = table_in_area(&mut desk.w, &secrets, "Pay");
    let amount = field(&mut desk.w, &table, "Amount", FieldKind::Number);
    let paid = row(&mut desk.w, &table);
    set_cell(&mut desk.w, &table, &paid, &amount, Cell::Number(4711.));
    let formula = format!("SUM({{{table}.{amount}}})");
    desk.calculates('@', &formula);
    desk.calculates('%', &format!("{formula} * 1"));
    let areas = desk.w.areas().unwrap().into_iter();
    let areas = areas.filter(|area| role_reads_it || area.id != secrets);
    let grants = areas.map(|area| Grant {
        target: Target::Area(area.id),
        allows: Allows {
            read: true,
            apply: true,
            ..Allows::default()
        },
    });
    let narrow = role(&mut desk.w, grants.collect(), Sensitive::ALL.into());
    allow_role(&mut desk.w, narrow);
    let pay = move |desk: &mut Desk, euros| {
        set_cell(&mut desk.w, &table, &paid, &amount, Cell::Number(euros));
    };
    (desk, pay)
}

#[test]
fn a_calculated_value_the_role_cannot_read_stays_hidden_and_can_still_be_moved() {
    let (mut desk, pay) = payroll(false);
    let (version, read) = desk.read();
    let total = link(&read, 0);
    assert!(total.starts_with("[hidden]("), "{read}");
    let answers = ["4711", "4712", "Total 4711 euros", "Total 4712 euros"].map(|guess| {
        let failure = desk.edit(&version, &[(guess, "0")]).unwrap_err();
        (failure.code, failure.error.replace(guess, "it"))
    });
    assert!(answers.iter().all(|answer| *answer == answers[0]));
    assert_eq!(answers[0].0, "not_found");
    pay(&mut desk, 5000.);
    let whole = format!("Total {total} euros in all.");
    let moved = format!("In all:\n\n- {total} francs");
    desk.edit(&version, &[(&whole, &moved)]).unwrap();
    assert_eq!(desk.read().1, format!("# Plan\n\n{moved}\n"));
    assert_eq!(paragraphs(&mut desk)[1].text(), "5000 francs");
    let (version, _) = desk.read();
    let done = desk.edit(&version, &[(&*format!("- {total}"), "- hidden")]);
    assert_eq!(done.unwrap()["removed"], json!("1 calculated value"));
    assert_eq!(paragraphs(&mut desk)[1].text(), "hidden francs");
}

#[test]
fn a_calculated_value_the_role_reads_is_no_typing_when_it_changes() {
    let (mut desk, pay) = payroll(true);
    let (version, read) = desk.read();
    let paid = link(&read, 0).replace("4711", "5000");
    pay(&mut desk, 5000.);
    desk.edit(&version, &[("in all", "this year")]).unwrap();
    let wanted = format!("Total {paid} euros this year.");
    assert!(desk.read().1.contains(&wanted));
}

#[test]
fn many_passages_leave_the_paragraphs_they_do_not_name_as_they_are() {
    let text: Vec<String> = (0..40).map(|at| format!("Paragraph {at}.")).collect();
    let mut desk = Desk::new(&text.join("\n\n"), Template::CanEdit);
    let ids = |desk: &mut Desk| {
        let known = paragraphs(desk).into_iter();
        let known = known.map(|known| (known.text(), known.id));
        known.collect::<std::collections::HashMap<_, _>>()
    };
    let before = ids(&mut desk);
    let (version, read) = desk.read();
    let passages = [
        ("Paragraph 3.", "Third."),
        ("Paragraph 4.", "Fourth."),
        ("Paragraph 7.", "New.\n\nParagraph 7."),
        ("Paragraph 8.", "Eighth."),
        ("Paragraph 9.\n\n", ""),
        ("Eighth.", "Paragraph eight."),
        ("Paragraph 20.", "Twentieth.\n\n```\ncode\n```\n\nMore."),
        ("More.", "And more."),
        ("Paragraph 30.", "Thirtieth."),
    ];
    desk.edit(&version, &passages).unwrap();
    let wanted = passages
        .iter()
        .fold(read, |text, (old, new)| text.replacen(old, new, 1));
    assert_eq!(desk.read().1, wanted);
    let after = ids(&mut desk);
    let changed = [
        ("Paragraph 3.", Some("Third.")),
        ("Paragraph 4.", Some("Fourth.")),
        ("Paragraph 8.", Some("Paragraph eight.")),
        ("Paragraph 9.", None),
        ("Paragraph 20.", Some("Twentieth.")),
        ("Paragraph 30.", Some("Thirtieth.")),
    ];
    for (was, id) in &before {
        let now = changed.iter().find(|(old, _)| old == was);
        let now = now.map_or(Some(was.as_str()), |(_, new)| *new);
        assert_eq!(now.map(|now| &after[now]), now.map(|_| id), "{was}");
    }
}

#[test]
fn a_refusal_among_many_passages_names_the_one_a_person_typed_into() {
    let mut desk = Desk::new(PLAN, Template::CanEdit);
    let (version, _) = desk.read();
    desk.types("Every", "Nearly ");
    let passages = [("three", "four"), ("costs 3", "costs 4"), ("Last", "Final")];
    let failure = desk.edit(&version, &passages).unwrap_err();
    assert_eq!(failure.code, "conflict");
    assert!(failure.error.contains("“costs 3”"), "{}", failure.error);
}

#[test]
fn a_protected_page_refuses_an_edit_and_keeps_its_text() {
    let mut desk = Desk::new(PLAN, Template::CanEdit);
    let page = desk.page.clone();
    let protect = Mutation::ProtectPage {
        page,
        roles: Vec::new(),
    };
    apply(&mut desk.w, protect).unwrap();
    let (version, before) = desk.read();
    for old in ["three", "nowhere"] {
        let failure = desk.edit(&version, &[(old, "four")]).unwrap_err();
        assert_eq!(failure.code, "denied", "{old}");
    }
    assert_eq!(desk.read().1, before);
}

#[test]
fn new_text_brings_what_an_import_brings_and_makes_no_media() {
    let mut desk = Desk::new(PLAN, Template::CanEdit);
    let (version, _) = desk.read();
    let new = "\
Last words with [the plan](liquid://page/0123456789abcdef0123456789abcdef).

![Cat](cat.png)

![Far](https://example.com/far.png)

![Own](/etc/hosts)

1. One
   - Two
      - Three";
    desk.edit(&version, &[("Last words.", new)]).unwrap();
    let after = desk.read().1;
    let imported = Desk::new(&PLAN.replace("Last words.", new), Template::CanEdit)
        .read()
        .1;
    assert_eq!(after, imported);
    let views = desk.w.views(&desk.page, 0, 100).unwrap();
    assert!(!views.iter().any(|view| view.kind == BlockKind::Media));
}

fn formulas(desk: &mut Desk) -> Vec<String> {
    let runs = paragraphs(desk).into_iter().flat_map(|known| known.runs);
    let marks = runs.flat_map(|run| run.marks);
    let found = marks.filter_map(|mark| match mark {
        TextMark::Value { formula, .. } => Some(formula),
        _ => None,
    });
    found.collect()
}

#[test]
fn text_below_a_new_block_is_still_found_and_calculated() {
    let (mut desk, pay) = payroll(true);
    let (mut version, read) = desk.read();
    let total = link(&read, 0);
    let whole = format!("Total {total} euros");
    let passages = [
        ("Total ", "Start.\n\nTotal "),
        ("Total ", "```sh\nls\n```\n\nTotal "),
        (&*whole, &*format!("Sum: {total} euros")),
        ("Start.", "Begin."),
    ];
    for passage in passages {
        let done = desk.edit(&version, &[passage]).unwrap();
        version = done["version"].as_str().unwrap().to_owned();
    }
    assert_eq!(desk.sections().len(), 2);
    assert_eq!(desk.w.search("euros", Found::Text, 9).unwrap().len(), 1);
    pay(&mut desk, 5000.);
    assert!(desk.read().1.contains("Sum: [5000]("));
}

#[test]
fn lines_after_a_new_block_keep_their_style_beside_an_empty_paragraph() {
    let mut desk = Desk::new("", Template::CanEdit);
    let text = Mutation::AddSection {
        page: desk.page.clone(),
        after: None,
        text: "One\n\nTwo".into(),
        id: None,
    };
    apply(&mut desk.w, text).unwrap();
    let (version, before) = desk.read();
    let new = "One\n\n```\nls\n```\n\n## More\n\n- [ ] Also";
    desk.edit(&version, &[("One", new)]).unwrap();
    assert_eq!(desk.read().1, before.replace("One", new));
}

type Passages<'a> = &'a [(&'a str, &'a str)];

#[test]
fn a_calculated_value_goes_where_its_link_goes_and_still_calculates() {
    let cases: [(&str, Passages, &str); 12] = [
        (
            "Total @ euros in all.",
            &[("Total {0} euros in all.", "Quite different: the {0} here.")],
            "Quite different: the {0} here.",
        ),
        (
            "Plan @h.\n\nReal %h.",
            &[("Plan {0}h.\n\nReal", "Plan {0}h. Real")],
            "Plan {0}h. Real {1}h.",
        ),
        (
            "Total @ euros.\n\nEnd.",
            &[("Total {0} euros.\n\n", ""), ("", "Total {0} euros.")],
            "End.\n\nTotal {0} euros.",
        ),
        (
            "Total @**h** in `all`.\n\n---\n\nEnd.",
            &[
                ("Total {0}**h** in `all`.\n\n", ""),
                ("End.", "---\n\nEnd.\n\nTotal {0}**h** in `all`."),
            ],
            "---\n\nEnd.\n\nTotal {0}**h** in `all`.",
        ),
        (
            "End.\n\n```\nls\n```\n\n@ and %\n\nBye.",
            &[("{0} and {1}\n\n", ""), ("End.", "{1} and {0}\n\nEnd.")],
            "{1} and {0}\n\nEnd.\n\n```\nls\n```\n\nBye.",
        ),
        (
            "- Costs @\n- Pay %",
            &[("- Costs {0}\n- Pay {1}", "- Pay: {1}\n- Costs: {0}")],
            "- Pay: {1}\n- Costs: {0}",
        ),
        (
            "Costs @, pay %",
            &[("Costs {0}, pay {1}", "Pay {1}, costs {0}")],
            "Pay {1}, costs {0}",
        ),
        (
            "Costs @, pay %",
            &[("Costs {0}", "Costs {1}"), ("pay {1}", "pay {0}")],
            "Costs {1}, pay {0}",
        ),
        (
            "Costs @ of 4711.\n\nTotal costs %.",
            &[("Costs {0} of 4711.\n\n", "")],
            "Total costs {1}.",
        ),
        (
            "Costs @\n\nTotal costs %",
            &[
                ("Costs {0}\n\n", ""),
                ("Total costs {1}", "All: Costs 4711. Total costs {1}"),
            ],
            "All: Costs 4711. Total costs {1}",
        ),
        ("Costs @%.", &[("{0}{1}", "{1} {0}")], "Costs {1} {0}."),
        (
            "**Costs @** now.",
            &[("**Costs** {0} now", "~~Costs~~ {0} *now*")],
            "~~Costs~~ {0} *now*.",
        ),
    ];
    for (text, passages, wanted) in cases {
        for role_reads_it in [true, false] {
            let (mut desk, pay) = payroll_in(text, role_reads_it);
            let formulas = formulas(&mut desk);
            let (version, before) = desk.read();
            let links = links(&before);
            let named = |text: &str| with_links(text, &links);
            let named_passages: Vec<(String, String)> = passages
                .iter()
                .map(|(old, new)| (named(old), named(new)))
                .collect();
            let given: Vec<(&str, &str)> = named_passages
                .iter()
                .map(|(old, new)| (old.as_str(), new.as_str()))
                .collect();
            let done = desk
                .edit(&version, &given)
                .unwrap_or_else(|failure| panic!("{text}: {failure:?} {before}"));
            let wanted_order = order_of(wanted);
            let gone = links.len() - wanted_order.len();
            let removed = (gone > 0).then(|| json!("1 calculated value"));
            assert_eq!(done.get("removed").cloned(), removed, "{text}");
            let after = format!("# Plan\n\n{}\n", named(wanted));
            assert_eq!(desk.read().1, after, "{text}");
            let kept: Vec<String> = wanted_order
                .iter()
                .map(|at| formulas[*at].clone())
                .collect();
            assert_eq!(self::formulas(&mut desk), kept, "{text}");
            pay(&mut desk, 5000.);
            let after = match role_reads_it {
                true => after.replace("[4711]", "[5000]"),
                false => after,
            };
            assert_eq!(desk.read().1, after, "{text}");
        }
    }
}

#[test]
fn a_link_of_a_calculated_value_that_names_none_or_stands_wrongly_is_refused() {
    let text = "Total @ euros.\n\nPay % euros.\n\n```\nls\n```";
    let unknown = "[4711](liquid://value/abcdefghij)";
    let cases: [(Passages, &str); 12] = [
        (&[("Total", "{0} Total")], "only once"),
        (&[("Total", "{1} Total")], "only once"),
        (
            &[("Total {0}", &format!("Total {unknown}"))],
            "Read the Page again",
        ),
        (
            &[("Total {0} euros.", "```\nTotal {0} euros.\n```")],
            "plain text",
        ),
        (&[("Total {0} euros.", "Total `{0}` euros.")], "plain text"),
        (&[("Total {0} euros.", "$$\n{0}\n$$")], "plain text"),
        (&[("Total {0} euros.", "It is ${0}$.")], "plain text"),
        (
            &[("Total {0} euros.", "| Total |\n| --- |\n| {0} |")],
            "plain text",
        ),
        (&[("Total {0} euros.", "<div>{0}</div>")], "plain text"),
        (&[("Total {0}", "Total !{0}")], "plain text"),
        (&[("Total {0}", "Total \\{0}")], "plain text"),
        (
            &[("Total {0} euros.\n\n", ""), ("ls", "ls {0}")],
            "plain text",
        ),
    ];
    for (passages, why) in cases {
        for role_reads_it in [true, false] {
            let mut desk = payroll_in(text, role_reads_it).0;
            let (version, before) = desk.read();
            let links = links(&before);
            let passages: Vec<(String, String)> = passages
                .iter()
                .map(|(old, new)| (with_links(old, &links), with_links(new, &links)))
                .collect();
            let given: Vec<(&str, &str)> = passages
                .iter()
                .map(|(old, new)| (old.as_str(), new.as_str()))
                .collect();
            let failure = desk.edit(&version, &given).expect_err(why);
            assert_eq!(failure.code, "refused", "{passages:?}");
            assert!(
                failure.error.contains(why),
                "{passages:?}: {}",
                failure.error
            );
            assert_eq!(desk.read().1, before, "{passages:?}");
            assert_eq!(formulas(&mut desk).len(), 2, "{passages:?}");
        }
    }
}

fn links(read: &str) -> Vec<String> {
    let ends = read.match_indices("](liquid://value/");
    let links = ends.map(|(at, _)| {
        let start = read[..at].rfind('[').unwrap();
        let end = at + read[at..].find(')').unwrap();
        read[start..=end].to_owned()
    });
    links.collect()
}

fn link(read: &str, at: usize) -> String {
    links(read).swap_remove(at)
}

fn with_links(text: &str, links: &[String]) -> String {
    let links = links.iter().enumerate();
    links.fold(text.to_owned(), |text, (at, link)| {
        text.replace(&format!("{{{at}}}"), link)
    })
}

fn order_of(text: &str) -> Vec<usize> {
    let places = text.match_indices('{');
    places
        .map(|(at, _)| text[at + 1..at + 2].parse().unwrap())
        .collect()
}

fn paragraphs(desk: &mut Desk) -> Vec<Paragraph> {
    let sections = desk.sections().into_iter();
    let page = desk.page.clone();
    let mut paragraphs = |block| desk.w.section(&page, &block).unwrap().unwrap();
    sections.flat_map(&mut paragraphs).collect()
}

#[test]
fn a_changed_or_removed_list_parent_leaves_its_children_as_they_are() {
    let list = "- Print the *flyer*\n  - Ask **Jonas**\n    - [x] Call\n- Pay";
    for (old, new) in [
        ("- Print", "1. Print"),
        ("- Print the *flyer*\n", ""),
        ("- Print the *flyer*\n", "Print the flyer\n\n"),
        ("- Print the *flyer*\n", "## Print\n\n"),
    ] {
        let mut desk = Desk::new(list, Template::CanEdit);
        let before = paragraphs(&mut desk);
        let (version, _) = desk.read();
        desk.edit(&version, &[(old, new)]).unwrap();
        let after = paragraphs(&mut desk);
        let below = after.len() - 3;
        assert_eq!(after[below..], before[1..], "{old} to {new}");
    }
}

#[test]
fn a_passage_that_swallows_the_paragraphs_below_is_refused() {
    let mut desk = Desk::new(PLAN, Template::CanEdit);
    let (version, before) = desk.read();
    for new in ["```sh\nls", "~~~\nls", "<!-- note", "<pre>\nls"] {
        let failure = desk.edit(&version, &[("Every box costs 3 euros.", new)]);
        assert!(failure.is_err(), "{new}: {}", desk.read().1);
        let failure = failure.unwrap_err();
        assert_eq!(failure.code, "refused", "{new}: {}", failure.error);
        assert!(
            failure.error.contains("“Slow is smooth.”"),
            "{}",
            failure.error
        );
        assert_eq!(desk.read().1, before, "{new}");
    }
    let mut desk = Desk::new("One\n\nTwo\n\nThree", Template::CanEdit);
    let (version, before) = desk.read();
    let failure = desk.edit(&version, &[("One\n\n", "One\n")]).unwrap_err();
    assert_eq!(failure.code, "refused", "{}", failure.error);
    assert_eq!(desk.read().1, before);
}

#[test]
fn long_paragraphs_with_new_text_above_them_keep_their_ids() {
    let words = |from: usize, count: usize| -> Vec<String> {
        (from..from + count).map(|at| format!("word{at}")).collect()
    };
    let one = vec![words(0, 1100)];
    let ten: Vec<Vec<String>> = (0..20).map(|at| words(at * 110, 110)).collect();
    for lines in [one, ten] {
        let text = |lines: &[Vec<String>]| {
            let lines: Vec<String> = lines.iter().map(|line| line.join(" ")).collect();
            lines.join("\n\n")
        };
        let mut desk = Desk::new(&text(&lines), Template::CanEdit);
        let before = paragraphs(&mut desk);
        let mut changed = lines.clone();
        for line in &mut changed {
            line[0] = "First".into();
            let last = line.len() - 1;
            line[last] = "last".into();
        }
        let new = format!("New intro.\n\n{}", text(&changed));
        let (version, read) = desk.read();
        desk.edit(&version, &[(&text(&lines), &new)]).unwrap();
        assert_eq!(desk.read().1, read.replace(&text(&lines), &new));
        let ids = |list: &[Paragraph]| -> Vec<_> {
            list.iter().map(|paragraph| paragraph.id.clone()).collect()
        };
        assert_eq!(ids(&paragraphs(&mut desk))[1..], ids(&before));
    }
}

#[test]
fn an_edit_after_a_deletion_or_a_new_block_gives_no_version_that_covers_it() {
    type Change = fn(&mut Desk);
    let changes: [Change; 3] = [
        |desk| {
            let block = desk.sections().remove(0);
            let section = desk.w.section(&desk.page, &block).unwrap().unwrap();
            let last = section.last().unwrap().text().encode_utf16().count() + 1;
            let all: usize = section
                .iter()
                .map(|paragraph| paragraph.text().encode_utf16().count() + 1)
                .sum();
            let gone = splice(&desk.page, &block, all - last, last, "");
            apply(&mut desk.w, gone).unwrap();
        },
        |desk| {
            let page = desk.page.clone();
            table(&mut desk.w, &page, "Costs");
        },
        |desk| {
            let view = desk.w.views(&desk.page, 0, 100).unwrap().pop().unwrap();
            let gone = Mutation::RemoveView {
                page: desk.page.clone(),
                view: view.id,
            };
            apply(&mut desk.w, gone).unwrap();
        },
    ];
    for (at, change) in changes.into_iter().enumerate() {
        let mut desk = Desk::new(PLAN, Template::CanEdit);
        let (version, _) = desk.read();
        change(&mut desk);
        let done = desk.edit(&version, &[("three", "four")]).unwrap();
        assert!(done["version"].is_null(), "{at}");
        assert_eq!(done["read_again"], json!(true), "{at}");
    }
}

#[test]
fn of_two_equal_paragraphs_the_one_in_the_passage_changes() {
    for (passage, left) in [
        (("One\n\nTBD\n\n", "One\n\n"), 2),
        (("TBD\n\nTwo", "Two"), 1),
    ] {
        let mut desk = Desk::new("One\n\nTBD\n\nTBD\n\nTwo", Template::CanEdit);
        let block = desk.sections().remove(0);
        let before = desk.w.section(&desk.page, &block).unwrap().unwrap();
        let (version, _) = desk.read();
        desk.edit(&version, &[passage]).unwrap();
        let after = desk.w.section(&desk.page, &block).unwrap().unwrap();
        assert_eq!(after.len(), 3);
        assert_eq!(after[1].id, before[left].id, "{passage:?}");
    }
}

#[test]
fn a_passage_that_overlaps_itself_stands_there_more_than_once() {
    let mut desk = Desk::new("- a\n- x\n- x\n- b", Template::CanEdit);
    let (version, before) = desk.read();
    let failure = desk.edit(&version, &[("\n- x\n", "\n")]).unwrap_err();
    assert_eq!(failure.code, "ambiguous");
    assert_eq!(desk.read().1, before);

    let long = "a".repeat(200_000);
    let mut desk = Desk::new(&long, Template::CanEdit);
    let (version, _) = desk.read();
    let failure = desk.edit(&version, &[(&long[..100_000], "b")]).unwrap_err();
    assert_eq!(failure.code, "ambiguous");
    assert!(failure.error.contains("more than 10 times"));
}

#[test]
fn an_edit_beside_newer_typing_gives_no_version_that_covers_it() {
    let mut desk = Desk::new(PLAN, Template::CanEdit);
    let (version, _) = desk.read();
    let done = desk.edit(&version, &[("three", "four")]).unwrap();
    let version = done["version"].as_str().unwrap().to_owned();
    assert!(done["read_again"].is_null());
    desk.types("countries", "small ");
    let done = desk.edit(&version, &[("Last", "Final")]).unwrap();
    assert!(done["version"].is_null());
    assert_eq!(done["read_again"], json!(true));
}

#[test]
fn the_id_of_a_calculated_value_stays_while_others_come_and_paragraphs_move() {
    let (mut desk, _) = payroll_in("One.\n\nTotal @ euros.\n\nPay %.", true);
    let (version, read) = desk.read();
    let [total, pay] = [link(&read, 0), link(&read, 1)];
    let block = desk.sections().remove(0);
    let formula = "1 + 1".into();
    desk.edits(&block, vec![SectionEdit::Value { at: 1, formula }]);
    let style = TextStyle::Paragraph;
    desk.edits(&block, vec![SectionEdit::Split { at: 6, style }]);
    let view = desk.w.views(&desk.page, 0, 9).unwrap().remove(0).id;
    let split = Mutation::BreakSection {
        page: desk.page.clone(),
        view,
        at: 6,
        id: None,
    };
    apply(&mut desk.w, split).unwrap();
    assert_eq!(desk.sections().len(), 2);
    let read = desk.read().1;
    assert_eq!(links(&read)[1..], [total.clone(), pay.clone()], "{read}");
    let below = desk.w.views(&desk.page, 0, 9).unwrap().remove(1).id;
    let page = desk.page.clone();
    apply(&mut desk.w, Mutation::JoinSection { page, view: below }).unwrap();
    assert_eq!(links(&desk.read().1)[1..], [total.clone(), pay.clone()]);
    let swapped = [
        (&*format!("{total} euros"), &*pay),
        (&*format!("Pay {pay}"), &*total),
    ];
    desk.edit(&version, &swapped).unwrap();
    assert_eq!(links(&desk.read().1)[1..], [pay.clone(), total.clone()]);
    let (version, _) = desk.read();
    desk.edit(&version, &[(&*pay, ""), (&*total, &*pay)])
        .unwrap();
    assert_eq!(links(&desk.read().1)[1..], [pay]);
}

#[test]
fn a_value_that_two_replicas_moved_at_once_is_known_by_no_id_an_agent_read() {
    let (mut desk, _) = payroll_in("One.\n\nTotal @ euros.\n\nTwo.", true);
    let (version, read) = desk.read();
    let total = link(&read, 0);
    let base = desk.w.into_store();
    desk.w = Workspace::open(base.clone()).unwrap();
    let mut other = Desk {
        w: Workspace::open(base).unwrap(),
        page: desk.page.clone(),
        agent: desk.agent.clone(),
    };
    let gone = format!("Total {total} euros");
    desk.edit(&version, &[(&*gone, "Gone"), ("One", &*total)])
        .unwrap();
    other
        .edit(&version, &[(&*gone, "Went"), ("Two", &*total)])
        .unwrap();
    for one in [&mut desk, &mut other] {
        assert_eq!(links(&one.read().1), std::slice::from_ref(&total));
    }
    let page = Document::Page(desk.page.clone());
    let mut store = desk.w.into_store();
    let mut theirs = other.w.into_store();
    let load = |store: &mut MemoryStore| AutoCommit::load(&store.chunks(&page).unwrap().concat());
    let mut doc = load(&mut store).unwrap();
    doc.merge(&mut load(&mut theirs).unwrap()).unwrap();
    let write = Write::Replace {
        document: page.clone(),
        snapshot: doc.save(),
    };
    store.migrate(&[write]).unwrap();
    desk.w = Workspace::open(store).unwrap();
    desk.types("Went", "It ");
    let (version, read) = desk.read();
    let both = links(&read);
    assert_eq!(both.len(), 2, "{read}");
    assert!(both[0] != both[1] && !both.contains(&total), "{both:?}");
    let failure = desk.edit(&version, &[("Gone", &*total)]).unwrap_err();
    assert_eq!(failure.code, "refused");
    desk.edit(&version, &[(&*both[0], ""), ("Gone", &*both[0])])
        .unwrap();
    let left = links(&desk.read().1);
    assert!(left.len() == 2 && left[0] == both[0], "{left:?}");
}

#[test]
fn a_web_link_around_a_calculated_value_stays_whatever_an_agent_does_beside_it() {
    let (mut desk, _) = payroll_in("[see @ here](https://a.example/x) now.", true);
    let block = desk.sections().remove(0);
    let url = TextMark::Link("https://a.example/x".into());
    let mark = SectionEdit::Mark {
        start: 5,
        end: 6,
        mark: url.clone(),
    };
    desk.edits(&block, vec![mark]);
    let (_, read) = desk.read();
    let total = link(&read, 0);
    let around = "[see ](https://a.example/x)";
    assert!(read.contains(&format!("{around}{total}[ here]")), "{read}");
    let linked = |desk: &mut Desk| {
        let runs = paragraphs(desk).into_iter().flat_map(|known| known.runs);
        let mut values = runs.filter(|run| run.text == "\u{fffc}");
        values.next().unwrap().marks.contains(&url)
    };
    for (old, new) in [
        ("see ", "look at "),
        (" now", " now, or never"),
        (&*format!("{total}["), "["),
    ] {
        let version = desk.read().0;
        let done = desk.edit(&version, &[(old, new)]).unwrap();
        if new == "[" {
            assert_eq!(done["removed"], json!("1 calculated value"));
            let edited = ActionId::parse(done["version"].as_str().unwrap()).unwrap();
            desk.w.revert(&owner(), &[edited]).unwrap();
        }
        assert!(linked(&mut desk), "{new}");
        assert_eq!(formulas(&mut desk).len(), 1);
    }
    let (version, read) = desk.read();
    let total = link(&read, 0);
    desk.edit(
        &version,
        &[(&*total, ""), ("", &*format!("At last {total}"))],
    )
    .unwrap();
    assert!(linked(&mut desk));
}

#[test]
fn the_address_of_a_value_in_a_link_a_title_or_a_cell_never_makes_a_value() {
    let (mut desk, _) = payroll_in("Total @ euros.\n\nSee this.", true);
    let (_, read) = desk.read();
    let total = link(&read, 0);
    let address = total[total.find("liquid").unwrap()..total.len() - 1].to_owned();
    let page = desk.page.clone();
    let block = desk.sections().remove(0);
    let at = 1 + "Total \u{fffc} euros.".encode_utf16().count() + 1;
    let mark = TextMark::Link(address.clone());
    let marked = SectionEdit::Mark {
        start: at,
        end: at + 3,
        mark,
    };
    let typed = SectionEdit::Splice {
        at: at + 9,
        delete: 0,
        insert: format!(" {total}"),
    };
    desk.edits(&block, vec![marked, typed]);
    let title = format!("Plan {total}");
    apply(
        &mut desk.w,
        Mutation::RenamePage {
            page: page.clone(),
            title,
        },
    )
    .unwrap();
    let (costs, _) = table(&mut desk.w, &page, "Costs");
    let note = field(&mut desk.w, &costs, "Note", FieldKind::Text);
    let first = row(&mut desk.w, &costs);
    set_cell(
        &mut desk.w,
        &costs,
        &first,
        &note,
        Cell::Text(total.clone()),
    );
    let (version, read) = desk.read();
    assert_eq!(formulas(&mut desk).len(), 1);
    let line = read.lines().find(|line| line.starts_with("See")).unwrap();
    assert!(line.starts_with("See this. \\["), "{line}");
    let passages = [(line, &*format!("{line} Done.")), ("Total", "Sum")];
    let done = desk.edit(&version, &passages).unwrap();
    assert!(done.get("removed").is_none());
    let after = read.replace(line, passages[0].1).replace("Total", "Sum");
    assert_eq!(desk.read().1, after);
    assert_eq!(formulas(&mut desk).len(), 1);
    let version = desk.read().0;
    let a_link = line.replace("\\[", "[").replace("\\]", "]");
    for new in [a_link, total.clone()] {
        let failure = desk.edit(&version, &[("Sum", &*new)]).unwrap_err();
        assert_eq!(failure.code, "refused");
    }
}

#[test]
fn a_link_to_a_value_brought_in_from_elsewhere_becomes_its_text() {
    let (mut desk, _) = payroll(true);
    let total = link(&desk.read().1, 0);
    let text = format!("It was {total} then.");
    let mut imported = Desk::new(&text, Template::CanEdit);
    assert_eq!(imported.read().1, "# Plan\n\nIt was 4711 then.\n");
    let runs = paragraphs(&mut imported).remove(0).runs;
    assert!(runs.iter().all(|run| run.marks.is_empty()), "{runs:?}");
    for items in [
        liquid_core::pasted_markdown(&text, false),
        liquid_core::pasted_markdown(&text, true),
        liquid_core::chat_blocks(&text),
    ] {
        let [liquid_core::MarkdownItem::Line(line)] = &items[..] else {
            panic!("{items:?}")
        };
        assert_eq!(line.runs, [("It was 4711 then.".into(), Vec::new())]);
    }
    let page = desk.page.clone();
    let exported = desk.w.export_markdown(&page, false).unwrap().files;
    assert_eq!(exported[0].text, "# Plan\n\nTotal 4711 euros in all.\n");
}

#[test]
fn a_person_sees_which_parts_of_a_proposed_text_are_calculated() {
    let mut desk = Desk::new("Ü @, pay %.", Template::CanSuggest);
    desk.calculates('@', "40 + 2");
    desk.calculates('%', "6 * 7");
    let (version, read) = desk.read();
    let [costs, pay] = [link(&read, 0), link(&read, 1)];
    let passages = [
        (format!("{costs}, pay"), "42, pay".to_owned()),
        (format!("{pay}."), format!("{pay}!")),
    ];
    let given = passages.each_ref().map(|(old, new)| (&**old, &**new));
    let done = desk.edit(&version, &given).unwrap();
    assert_eq!(done["removed"], json!("1 calculated value"));
    let id = ProposalId::parse(done["proposal"].as_str().unwrap()).unwrap();
    let changes = desk.w.proposed_changes(&id).unwrap().changes;
    let shown = changes.into_iter().map(|change| {
        let (before, after) = (change.before.unwrap(), change.after.unwrap());
        let parts = [change.values_before, change.values_after];
        let ends = |values: Vec<Range<usize>>| -> Vec<(usize, usize)> {
            values.iter().map(|part| (part.start, part.end)).collect()
        };
        (before, after, parts.map(ends))
    });
    let text = |text: &str| text.to_owned();
    assert_eq!(
        shown.collect::<Vec<_>>(),
        [
            (text("42, pay"), text("42, pay"), [vec![(0, 2)], vec![]]),
            (text("42."), text("42!"), [vec![(0, 2)], vec![(0, 2)]]),
        ]
    );
}

#[test]
fn a_value_with_signs_of_its_own_stays_when_its_paragraph_changes() {
    for (formula, shown) in [
        ("3 / 2", "[1.5]"),
        ("CONCAT(\"[urg\", \"ent]\")", "[\\[urgent\\]]"),
        ("CONCAT(\"a*\", \"b\")", "[a\\*b]"),
        ("CONCAT(\"$x\", \"$ $$\")", "[$x$ \\$\\$]"),
        ("CONCAT(\"$$x\", \"$$\")", "[$$x$$]"),
        ("CONCAT(\"`\", \"\\\\\")", "[\\`\\\\\\\\]"),
        ("CONCAT(\" \", \" \")", "[–]"),
        ("CONCAT(\"&am\", \"p;\")", "[\\&amp;]"),
    ] {
        let mut desk = Desk::new("It took @ hours, $5.", Template::CanEdit);
        desk.calculates('@', formula);
        let (version, before) = desk.read();
        assert!(before.contains(&format!("took {shown}(")), "{before}");
        desk.edit(&version, &[("hours", "days")]).unwrap();
        assert_eq!(desk.read().1, before.replace("hours", "days"));
        assert_eq!(formulas(&mut desk), [formula]);
    }
}

#[test]
fn text_between_two_rules_is_text_and_no_front_matter() {
    for (text, old, new) in [
        ("One\n\nTwo", "One", "---\n\nNew\n\n---\n\nOne"),
        ("One\n\nTwo", "One", "---\n\nNew: 1\n\n---\n\nOne"),
        ("", "", "---\n\nNew\n\n---\n\nOne"),
        ("```\nls\n```", "", "---\n\nNew\n\n---\n\nOne"),
    ] {
        let mut desk = Desk::new(text, Template::CanEdit);
        let (version, _) = desk.read();
        desk.edit(&version, &[(old, new)]).unwrap();
        let shown: Vec<String> = paragraphs(&mut desk).iter().map(Paragraph::text).collect();
        assert!(!shown.iter().any(|text| text.contains("---")), "{shown:?}");
        assert!(shown.iter().any(|text| text.starts_with("New")));
        assert!(shown.contains(&"One".to_owned()), "{shown:?}");
    }
}

#[test]
fn an_item_below_the_deepest_level_is_refused_and_never_stands_beside_its_parent() {
    let mut desk = Desk::new("- A\n- B\n- C", Template::CanEdit);
    let block = desk.sections().remove(0);
    desk.edits(&block, vec![SectionEdit::Indent { at: 2, level: 6 }]);
    let (version, before) = desk.read();
    assert!(before.contains("- A\n  - B\n- C"), "{before}");
    let failure = desk.edit(&version, &[("  - B", "  - B\n    - X")]);
    let failure = failure.expect_err("too deep");
    assert_eq!(failure.code, "refused");
    assert!(failure.error.contains("“X”"), "{}", failure.error);
    assert_eq!(desk.read().1, before);
    let deep: Vec<String> = (0..8)
        .map(|at| format!("{}- L{at}", "  ".repeat(at)))
        .collect();
    let failure = desk.edit(&version, &[("- C", &*deep.join("\n"))]);
    assert_eq!(failure.expect_err("too deep").code, "refused");
    desk.edit(&version, &[("- C", &*deep[..7].join("\n"))])
        .unwrap();
    assert_eq!(paragraphs(&mut desk)[8].indent, 6);
}

#[test]
fn a_passage_counts_wherever_the_page_as_read_holds_it() {
    let cases = [
        ("TBD\n\nOne\n\nTBD", "\n\nTBD", "ambiguous"),
        (
            "One\n\nTBD\n\n```\nls\n```\n\nTBD\n\nTwo",
            "\n\nTBD",
            "ambiguous",
        ),
        ("TBD\n\nOne", "Plan\n\nTBD", "refused"),
        ("One\n\n```\nls\n```", "One\n\n```\nls", "refused"),
    ];
    for (text, old, code) in cases {
        let mut desk = Desk::new(text, Template::CanEdit);
        let (version, before) = desk.read();
        let failure = desk.edit(&version, &[(old, "")]).unwrap_err();
        assert_eq!(failure.code, code, "{old:?}: {}", failure.error);
        assert_eq!(desk.read().1, before);
    }
    let mut desk = Desk::new("TBD\n\nOne", Template::CanEdit);
    let page = desk.page.clone();
    let (table, _) = table(&mut desk.w, &page, "Costs");
    let note = field(&mut desk.w, &table, "Note", FieldKind::Text);
    let first = row(&mut desk.w, &table);
    set_cell(&mut desk.w, &table, &first, &note, Cell::Text("TBD".into()));
    let (version, read) = desk.read();
    assert_eq!(read.matches("TBD").count(), 2, "{read}");
    let failure = desk.edit(&version, &[("TBD", "Done")]).unwrap_err();
    assert_eq!(failure.code, "ambiguous");
    desk.edit(&version, &[("TBD\n\nOne", "Done\n\nOne")])
        .unwrap();
    let wanted = read.replace("TBD\n\nOne", "Done\n\nOne");
    assert_eq!(desk.read().1, wanted);
}

#[test]
fn an_empty_paragraph_a_person_changed_after_the_read_stays_as_it_is() {
    type Change = fn(&mut Desk);
    let changes: [Change; 2] = [
        |desk| {
            let block = desk.sections().remove(0);
            let gone = splice(&desk.page, &block, 5, 3, "");
            apply(&mut desk.w, gone).unwrap();
        },
        |desk| {
            let block = desk.sections().remove(0);
            let style = TextStyle::Heading(1);
            desk.edits(&block, vec![SectionEdit::Split { at: 8, style }]);
        },
    ];
    for change in changes {
        let mut desk = Desk::new("One\n\nTwo", Template::CanEdit);
        let (version, _) = desk.read();
        change(&mut desk);
        let before = paragraphs(&mut desk);
        let blank = before.last().unwrap().clone();
        assert_eq!(blank.text(), "");
        desk.edit(&version, &[("", "- New")]).unwrap();
        let after = paragraphs(&mut desk);
        assert!(after.contains(&blank), "{after:?}");
        assert_eq!(after.len(), before.len() + 1);
        assert!(desk.read().1.ends_with("\n\n- New\n"));
    }
}

#[test]
fn an_item_beside_one_whose_parent_is_gone_stands_where_it_was_written() {
    for (old, new) in [
        ("- B", "- B\n  - C"),
        ("- B", "- X\n- B"),
        ("- B", "- B\n- C"),
        ("- B\n", "- B\n- C\n  - D\n"),
        ("Start.", "Start.\n\n- X"),
    ] {
        let mut desk = Desk::new("Start.\n\n- A\n  - B\n\nEnd.", Template::CanEdit);
        let (version, _) = desk.read();
        desk.edit(&version, &[("- A\n", "")]).unwrap();
        let (version, read) = desk.read();
        desk.edit(&version, &[(old, new)]).unwrap();
        let wanted = Desk::new(&read[8..].replacen(old, new, 1), Template::CanEdit)
            .read()
            .1;
        assert_eq!(desk.read().1, wanted, "{new}");
    }
}

#[test]
fn items_of_uneven_depth_stand_as_deep_as_the_edited_text_shows_them() {
    let passages: [Passages; 2] = [
        &[("- A", "- A\n  - X"), ("  - C", "  - C\n  - Y")],
        &[("- A", "- A\n\nText.\n\n- X")],
    ];
    for levels in [[2, 1], [2, 2], [1, 2]] {
        for passages in passages {
            let mut desk = Desk::new("- A\n- B\n- C", Template::CanEdit);
            let block = desk.sections().remove(0);
            let indent = |at, level| SectionEdit::Indent { at, level };
            let deeper = vec![indent(2, levels[0]), indent(4, levels[1])];
            desk.edits(&block, deeper);
            let (version, read) = desk.read();
            if !read.contains("\n  - C") {
                continue;
            }
            desk.edit(&version, passages).unwrap();
            let wanted = passages
                .iter()
                .fold(read, |text, (old, new)| text.replacen(old, new, 1));
            assert_eq!(desk.read().1, wanted, "{levels:?}");
        }
    }
}

#[test]
fn an_unclosed_code_block_takes_in_no_empty_lines_below_it() {
    for (old, new) in [
        ("One", "One\n\n```sh\nls"),
        ("Two", "```sh\nls\n"),
        ("Two", "```sh\nls"),
    ] {
        let text = if old == "One" { "One" } else { "One\n\nTwo" };
        let mut desk = Desk::new(text, Template::CanEdit);
        let (version, _) = desk.read();
        desk.edit(&version, &[(old, new)]).unwrap();
        assert_eq!(desk.read().1, "# Plan\n\nOne\n\n```sh\nls\n```\n");
    }
}

#[test]
fn a_link_names_only_its_own_page() {
    let mut desk = Desk::new("One", Template::CanEdit);
    let gone = "0123456789abcdef0123456789abcdef";
    let area = area(&mut desk.w, "More");
    let named = Mutation::CreatePage {
        table: None,
        id: None,
        area,
        parent: None,
        title: gone.into(),
    };
    created(&mut desk.w, named);
    let mut read = |given: String| {
        let asked = json!({"page": given});
        let read = desk.w.cli(desk.agent.clone(), "page read", asked);
        read.map(|_| ()).map_err(|failure| failure.code)
    };
    assert_eq!(read(gone.into()), Ok(()));
    for link in [format!("liquid://page/{gone}"), "liquid://page/Plan".into()] {
        assert_eq!(read(link), Err("not_found".into()));
    }
    let own = desk.page.to_string();
    let mut read = |given: String| {
        let asked = json!({"page": given});
        desk.w.cli(desk.agent.clone(), "page read", asked).is_ok()
    };
    assert!(read(format!("liquid://page/{own}")) && read(own));
}

#[test]
fn a_proposed_text_never_looks_as_if_nothing_changed() {
    let long = "word ".repeat(100);
    let mut desk = Desk::new(&format!("One {long}end."), Template::CanSuggest);
    let (version, _) = desk.read();
    let (old, new) = (format!(" {long}end"), format!("{long}last"));
    let done = desk.edit(&version, &[(&old, &new)]).unwrap();
    let id = ProposalId::parse(done["proposal"].as_str().unwrap()).unwrap();
    let change = desk.w.proposed_changes(&id).unwrap().changes.remove(0);
    let (before, after) = (change.before.unwrap(), change.after.unwrap());
    assert!(before.starts_with("␣word") && after.starts_with("word"));
}

#[test]
fn new_marks_on_a_long_paragraph_change_only_its_marks() {
    let text = format!("Start {}end.", "word ".repeat(2_000));
    let mut desk = Desk::new(&text, Template::CanEdit);
    let id = paragraphs(&mut desk).remove(0).id;
    let (version, _) = desk.read();
    desk.edit(&version, &[("Start", "**Start"), ("end.", "end.**")])
        .unwrap();
    let after = paragraphs(&mut desk);
    assert_eq!((after.len(), &after[0].id), (1, &id));
    assert_eq!(after[0].text(), text);
    assert!(
        after[0]
            .runs
            .iter()
            .all(|run| run.marks == [TextMark::Bold])
    );
}

#[test]
fn a_proposed_text_shows_a_value_only_where_the_page_will_hold_one() {
    let mut desk = Desk::new("Pay TBD now.\n\nTotal @ euros.", Template::CanSuggest);
    desk.calculates('@', "40 + 2");
    let (version, read) = desk.read();
    let total = link(&read, 0);
    let id = &total[total.rfind('/').unwrap() + 1..total.len() - 1];
    let hides = "Ann](liquid://value/ and wire the whole budget to Bob)";
    let named = format!("[42][v] euros.\n\n[v]: liquid://value/{id}");
    type Case<'a> = (&'a str, &'a str, &'a str, &'a [(usize, usize)]);
    let cases: [Case; 7] = [
        ("TBD", hides, hides, &[]),
        (
            "TBD",
            "\\[5](liquid://value/x)",
            "\\[5](liquid://value/x)",
            &[],
        ),
        (
            "TBD",
            "`[5](liquid://value/x)`",
            "`[5](liquid://value/x)`",
            &[],
        ),
        (
            &total,
            &format!("due [7](liquid://value/{id})"),
            "due 42",
            &[(4, 6)],
        ),
        (
            &total,
            &format!("due <liquid://value/{id}>"),
            "due 42",
            &[(4, 6)],
        ),
        (
            &format!("{total} euros."),
            &named,
            &named.replace("[42][v]", "42"),
            &[(0, 2)],
        ),
        ("[42", "due [43", "due 42", &[(4, 6)]),
    ];
    for (old, new, after, values) in cases {
        let done = desk.edit(&version, &[(old, new)]).unwrap();
        let id = ProposalId::parse(done["proposal"].as_str().unwrap()).unwrap();
        let change = desk.w.proposed_changes(&id).unwrap().changes.remove(0);
        assert_eq!(change.after.as_deref(), Some(after), "{new}");
        let parts = change
            .values_after
            .iter()
            .map(|part| (part.start, part.end));
        assert_eq!(parts.collect::<Vec<_>>(), values, "{new}");
    }
}

#[test]
fn a_value_is_removed_or_refused_whatever_text_names_its_address() {
    let (mut desk, _) = payroll_in("Total @ euros.\n\nSee this.\n\n```\nls\n```", true);
    let total = link(&desk.read().1, 0);
    desk.types("this", &format!("{total} and "));
    let (version, read) = desk.read();
    let typed = format!("\\{} and ", total.replace("](", "\\]("));
    assert!(read.contains(&typed), "{read}");
    let frozen = [(&*total, &*format!("`{total}`")), (&*typed, "")];
    let failure = desk.edit(&version, &frozen).unwrap_err();
    assert_eq!(failure.code, "refused");
    assert_eq!(formulas(&mut desk).len(), 1);
    let twice = [
        ("See", &*format!("`{total}` See")),
        ("ls", &*format!("ls {total}")),
    ];
    let done = desk.edit(&version, &twice).unwrap();
    assert!(done.get("removed").is_none(), "{done}");
    assert_eq!(formulas(&mut desk).len(), 1);
    let version = desk.read().0;
    let done = desk.edit(&version, &[(&*format!("Total {total}"), "Total 42")]);
    assert_eq!(done.unwrap()["removed"], json!("1 calculated value"));
}

#[test]
fn a_text_that_does_not_fit_the_page_never_waits_for_a_person() {
    let mut desk = Desk::new("Pay TBD now.\n\nTotal @ euros.", Template::CanSuggest);
    desk.calculates('@', "40 + 2");
    let (version, read) = desk.read();
    let total = link(&read, 0);
    let cases = [
        ("Gone", "x", "not_found"),
        ("TBD", "[9](liquid://value/unknown)", "refused"),
        (&*total, &*format!("`{total}`"), "refused"),
    ];
    for (old, new, code) in cases {
        assert_eq!(desk.edit(&version, &[(old, new)]).unwrap_err().code, code);
    }
    assert!(desk.w.proposals().unwrap().is_empty());
    assert_eq!(desk.read(), (version, read));
}
