#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    ActionId, Actor, Allows, BlockKind, Cell, FieldKind, Found, Grant, MarkdownFile, Mutation,
    PageId, Paragraph, Permission, ProposalId, SectionEdit, Sensitive, Target, Template, TextMark,
    TextStyle,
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
        (&[("# Plan", "# Idea")], "not_found"),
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
fn a_calculated_value_stays_while_the_text_around_it_changes() {
    let mut desk = Desk::new("Total  euros in all.", Template::CanEdit);
    let block = desk.sections().remove(0);
    let value = SectionEdit::Value {
        at: 7,
        formula: "40 + 2".into(),
    };
    let edit = Mutation::EditSection {
        page: desk.page.clone(),
        block: block.clone(),
        edits: vec![value],
    };
    apply(&mut desk.w, edit).unwrap();
    let (version, before) = desk.read();
    assert!(before.contains("Total 42 euros in all."), "{before}");
    let failure = desk.edit(&version, &[("42", "43")]).unwrap_err();
    assert_eq!(failure.code, "refused");
    desk.edit(&version, &[("Total 42 euros in all", "Sum: 42 francs")])
        .unwrap();
    assert!(desk.read().1.contains("Sum: 42 francs."));
    let section = desk.w.section(&desk.page, &block).unwrap().unwrap();
    let kept = section[0].runs.iter().flat_map(|run| &run.marks);
    assert_eq!(kept.count(), 1);
}

#[test]
fn an_agent_that_can_suggest_proposes_the_edit_and_a_later_change_of_the_text_refuses_it() {
    let mut desk = Desk::new(PLAN, Template::CanSuggest);
    let (version, before) = desk.read();
    for (old, new) in [("three", "four"), ("Last words", "The end")] {
        let done = desk.edit(&version, &[(old, new)]).unwrap();
        assert!(done["proposal"].is_string());
    }
    assert_eq!(desk.read().1, before);
    let proposals = desk.w.proposals().unwrap();
    let changes = desk.w.proposed_changes(&proposals[0].id).unwrap().changes;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].before.as_deref(), Some("three"));
    assert_eq!(changes[0].after.as_deref(), Some("four"));
    desk.types("Last words", "My ");
    let mut allow = |at: usize| {
        let id = &proposals[at].id;
        desk.w.approve(&owner(), &Permission::Owner, id).is_ok()
    };
    assert_eq!((allow(0), allow(1)), (true, false));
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
    for block in desk.sections() {
        let section = desk.w.section(&desk.page, &block).unwrap().unwrap();
        let units = section.iter().flat_map(|paragraph| {
            format!("\n{}", paragraph.text())
                .encode_utf16()
                .collect::<Vec<_>>()
        });
        let places: Vec<usize> = (0..)
            .zip(units)
            .filter(|(_, unit)| *unit == 64)
            .map(|(at, _)| at)
            .collect();
        for at in places {
            let gone = splice(&desk.page, &block, at, 1, "");
            apply(&mut desk.w, gone).unwrap();
            let value = Mutation::EditSection {
                page: desk.page.clone(),
                block: block.clone(),
                edits: vec![SectionEdit::Value {
                    at,
                    formula: formula.clone(),
                }],
            };
            apply(&mut desk.w, value).unwrap();
        }
    }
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
fn a_calculated_value_the_role_cannot_read_stays_hidden_from_reading_and_guessing() {
    let (mut desk, pay) = payroll(false);
    let (version, read) = desk.read();
    assert!(read.contains("Total hidden euros in all."), "{read}");
    let answers = ["4711", "4712", "Total 4711 euros", "Total 4712 euros"].map(|guess| {
        let failure = desk.edit(&version, &[(guess, "0")]).unwrap_err();
        (failure.code, failure.error.replace(guess, "it"))
    });
    assert!(answers.iter().all(|answer| *answer == answers[0]));
    assert_eq!(answers[0].0, "not_found");
    pay(&mut desk, 5000.);
    desk.edit(&version, &[("Total hidden euros", "Sum: hidden francs")])
        .unwrap();
    assert!(desk.read().1.contains("Sum: hidden francs in all."));
    let block = desk.sections().remove(0);
    let section = desk.w.section(&desk.page, &block).unwrap().unwrap();
    assert_eq!(section[0].text(), "Sum: 5000 francs in all.");
}

#[test]
fn a_calculated_value_the_role_reads_is_no_typing_when_it_changes() {
    let (mut desk, pay) = payroll(true);
    let (version, read) = desk.read();
    assert!(read.contains("Total 4711 euros"), "{read}");
    pay(&mut desk, 5000.);
    desk.edit(&version, &[("in all", "this year")]).unwrap();
    assert!(desk.read().1.contains("Total 5000 euros this year."));
}

#[test]
fn many_passages_leave_the_paragraphs_they_do_not_name_as_they_are() {
    let text: Vec<String> = (0..40).map(|at| format!("Paragraph {at}.")).collect();
    let mut desk = Desk::new(&text.join("\n\n"), Template::CanEdit);
    let block = desk.sections().remove(0);
    let ids = |desk: &mut Desk| {
        let section = desk.w.section(&desk.page, &block).unwrap().unwrap();
        let known = section.into_iter().map(|known| (known.text(), known.id));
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
    for (was, now) in [
        ("Paragraph 3.", "Third."),
        ("Paragraph 4.", "Fourth."),
        ("Paragraph 7.", "Paragraph 7."),
        ("Paragraph 8.", "Paragraph eight."),
        ("Paragraph 10.", "Paragraph 10."),
        ("Paragraph 20.", "Twentieth."),
    ] {
        assert_eq!(before[was], after[now], "{was}");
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
fn new_text_brings_what_an_import_brings_and_loads_nothing() {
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

fn formulas(desk: &mut Desk) -> usize {
    let mut count = 0;
    for block in desk.sections() {
        let section = desk.w.section(&desk.page, &block).unwrap().unwrap();
        let runs = section.iter().flat_map(|paragraph| &paragraph.runs);
        let marks = runs.flat_map(|run| &run.marks);
        count += marks
            .filter(|mark| matches!(mark, TextMark::Value { .. }))
            .count();
    }
    count
}

#[test]
fn text_below_a_new_block_is_still_found_and_calculated() {
    let (mut desk, pay) = payroll(true);
    let (version, _) = desk.read();
    let passages = [
        ("Total 4711", "Start.\n\nTotal 4711"),
        ("Total 4711", "```sh\nls\n```\n\nTotal 4711"),
    ];
    for passage in passages {
        desk.edit(&version, &[passage]).unwrap();
    }
    assert_eq!(desk.sections().len(), 2);
    assert_eq!(desk.w.search("euros", Found::Text, 9).unwrap().len(), 1);
    pay(&mut desk, 5000.);
    assert!(desk.read().1.contains("Total 5000 euros in all."));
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

#[test]
fn a_calculated_value_survives_or_refuses_what_happens_beside_it() {
    let whole = "Intro.\n\nTotal hidden euros in all.";
    let cases = [
        ("Intro.\n\nTotal hidden euros in", "Total hidden euros over"),
        ("Total ", "Sum: "),
        ("Total ", ""),
        (" euros in all.", ""),
        (whole, "Total hidden euros in all.\n\nIntro."),
        (whole, "One.\n\nTwo.\n\nThe hidden euros."),
    ];
    for (old, new) in cases {
        let mut desk = payroll(false).0;
        let (version, _) = desk.read();
        let start = [("Total", "Intro.\n\nTotal")];
        desk.edit(&version, &start).unwrap();
        let (version, before) = desk.read();
        desk.edit(&version, &[(old, new)]).unwrap();
        assert_eq!(desk.read().1, before.replace(old, new), "{old}");
        assert_eq!(formulas(&mut desk), 1, "{old}");
    }
}

type Passages<'a> = &'a [(&'a str, &'a str)];

#[test]
fn a_calculated_value_goes_where_its_text_goes_and_still_calculates() {
    let cases: [(&str, Passages, &str); 9] = [
        (
            "Total @ euros in all.",
            &[(
                "Total 4711 euros in all.",
                "Something quite different: the 4711 here.",
            )],
            "Something quite different: the 4711 here.",
        ),
        (
            "Plan @h.\n\nReal @h.",
            &[("Plan 4711h.\n\nReal", "Plan 4711h. Real")],
            "Plan 4711h. Real 4711h.",
        ),
        (
            "Total @ euros.\n\nEnd.",
            &[("Total 4711 euros.\n\n", ""), ("", "Total 4711 euros.")],
            "End.\n\nTotal 4711 euros.",
        ),
        (
            "Total @**h** in `all`.\n\n---\n\nEnd.",
            &[
                ("Total 4711**h** in `all`.\n\n", ""),
                ("End.", "---\n\nEnd.\n\nTotal 4711**h** in `all`."),
            ],
            "---\n\nEnd.\n\nTotal 4711**h** in `all`.",
        ),
        (
            "End.\n\n```\nls\n```\n\n@ and @\n\nBye.",
            &[("4711 and 4711\n\n", ""), ("End.", "4711 and 4711\n\nEnd.")],
            "4711 and 4711\n\nEnd.\n\n```\nls\n```\n\nBye.",
        ),
        (
            "Pay @ now.\n\n```\nls\n```",
            &[("Pay 4711 now.\n\n", "New.\n\n"), ("", "Pay 4711 now.")],
            "New.\n\n```\nls\n```\n\nPay 4711 now.",
        ),
        (
            "Pay @ now.\n\nOther.\n\nPay @ now.",
            &[("Other.", "One.\n\nTwo.")],
            "Pay 4711 now.\n\nOne.\n\nTwo.\n\nPay 4711 now.",
        ),
        (
            "- Pay @ now\n- Other",
            &[("- Pay 4711 now\n- Other", "- Other\n- Pay 4711 now")],
            "- Other\n- Pay 4711 now",
        ),
        (
            "Pay @ now.\n\nOther 4711.",
            &[("Pay 4711 now.\n\n", "")],
            "Other 4711.",
        ),
    ];
    for (text, passages, wanted) in cases {
        for shown in ["4711", "hidden"] {
            let (mut desk, pay) = payroll_in(text, shown == "4711");
            let values = text.matches('@').count();
            let read_as = |text: &str| {
                let kept = text.replace("Other 4711", "Other #");
                kept.replace("4711", shown).replace("Other #", "Other 4711")
            };
            let passages: Vec<(String, String)> = passages
                .iter()
                .map(|(old, new)| (read_as(old), read_as(new)))
                .collect();
            let passages: Vec<(&str, &str)> = passages
                .iter()
                .map(|(old, new)| (old.as_str(), new.as_str()))
                .collect();
            let (version, _) = desk.read();
            desk.edit(&version, &passages)
                .unwrap_or_else(|failure| panic!("{text}: {failure:?}"));
            let page =
                |shown: &str| format!("# Plan\n\n{}\n", read_as(wanted).replace(shown, "5000"));
            assert_eq!(
                desk.read().1,
                format!("# Plan\n\n{}\n", read_as(wanted)),
                "{text}"
            );
            let left = if wanted == "Other 4711." { 0 } else { values };
            assert_eq!(formulas(&mut desk), left, "{text}");
            if left > 0 && shown == "4711" {
                pay(&mut desk, 5000.);
                assert_eq!(desk.read().1, page("4711"), "{text}");
            }
        }
    }
}

#[test]
fn an_edit_that_would_freeze_or_cut_a_calculated_value_is_refused() {
    let total = "Total @ euros in all.\n\nEnd.";
    let hours = "Real @h.\n\nEnd.";
    let cases: [(&str, Passages); 12] = [
        (total, &[("4711", "4712")]),
        (total, &[("711 euros", "euros")]),
        (total, &[("4711", "47\n\n11")]),
        (total, &[("Total 4711", "Sum 4 7 1 1")]),
        (
            total,
            &[(
                "Total 4711 euros in all.",
                "```\nTotal 4711 euros in all.\n```",
            )],
        ),
        (total, &[("Total 4711 euros in all.", "$$\n4711\n$$")]),
        (
            total,
            &[(
                "Total 4711 euros in all.",
                "| Total | 4711 |\n| --- | --- |",
            )],
        ),
        (
            total,
            &[("Total 4711 euros in all.\n\n", ""), ("", "It was 4711.")],
        ),
        (
            total,
            &[("Total 4711 euros in all.\n\n", ""), ("", "```\n4711\n```")],
        ),
        (hours, &[("Real 4711h.\n\n", ""), ("", "It took 4711h.")]),
        (hours, &[("Real 4711h.", "```\nReal 4711h.\n```")]),
        (
            "Pay @ now.\n\nEnd.",
            &[
                ("Pay 4711 now.\n\n", ""),
                ("End.", "Pay 4711 now.\n\nPay 4711 now."),
            ],
        ),
    ];
    for (text, passages) in cases {
        for shown in ["4711", "hidden"] {
            let mut desk = payroll_in(text, shown == "4711").0;
            let read_as = |text: &str| match shown {
                "4711" => text.to_owned(),
                _ => text
                    .replace("4711", "hidden")
                    .replace("711 euros", "dden euros")
                    .replace("47\n\n11", "hid\n\nden"),
            };
            let passages: Vec<(String, String)> = passages
                .iter()
                .map(|(old, new)| (read_as(old), read_as(new)))
                .collect();
            let passages: Vec<(&str, &str)> = passages
                .iter()
                .map(|(old, new)| (old.as_str(), new.as_str()))
                .collect();
            let (version, before) = desk.read();
            let failure = desk.edit(&version, &passages).unwrap_err();
            assert_eq!(failure.code, "refused", "{passages:?}: {}", failure.error);
            assert_eq!(desk.read().1, before, "{passages:?}");
            assert_eq!(formulas(&mut desk), 1, "{passages:?}");
        }
    }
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
