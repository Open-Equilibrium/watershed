use crate::common;

use automerge::AutoCommit;
use common::*;
use liquid_channel::Failure;
use liquid_core::{
    ActionId, Actor, BlockKind, Cell, Document, Error, FieldKind, MarkdownFile, MemoryStore,
    Mutation, PageId, Paragraph, PassageError, Permission, ProposalId, SectionEdit, Sensitive,
    Store, Target, Template, TextMark, TextStyle, Write,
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
            roots: Vec::new(),
            area,
            parent: None,
            files,
            images: Vec::new(),
        };
        let page = id_of!(Page, created(&mut w, import));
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
                apply(&mut self.w, splice(&self.page, &block, at, 1, "")).unwrap();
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
                    apply(&mut self.w, splice(&self.page, &block, place, 0, typed)).unwrap();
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
    let (version, _) = desk.read();
    desk.edit(&version, &[("five", "six"), ("boxes = 5", "boxes = 6")])
        .unwrap();
    assert!(desk.read().1.contains("boxes = 6"));

    let mut desk = Desk::new(PLAN, Template::CanEdit);
    let (version, _) = desk.read();
    desk.types("Every", "Nearly ");
    let refused = desk.edit(&version, &[("three", "four"), ("costs 3", "costs 4")]);
    let told = refused.unwrap_err().error;
    assert!(told.contains("“costs 3”"), "{told}");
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
    let asked = json!({"page": "liquid://page/Plan"});
    let failure = desk.w.cli(desk.agent.clone(), "page read", asked);
    assert_eq!(failure.unwrap_err().code, "not_found", "a title is no link");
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
    let text = format!("One two.\n\nOne {long}end.");
    let mut desk = Desk::new(&text, Template::CanSuggest);
    let (version, _) = desk.read();
    let mut shown = |old: &str, new: &str| {
        let done = desk.edit(&version, &[(old, new)]).unwrap();
        let id = ProposalId::parse(done["proposal"].as_str().unwrap()).unwrap();
        let change = desk.w.proposed_changes(&id).unwrap().changes.remove(0);
        (change.before.unwrap(), change.after.unwrap())
    };
    let tab = shown("One two", "One\ttwo");
    assert_eq!(tab, ("One␣two".into(), "One⇥two".into()));
    let (before, after) = shown(&format!(" {long}end"), &format!("{long}last"));
    assert!(before.starts_with("␣word") && after.starts_with("word"));
}

fn payroll(role_reads_it: bool) -> (Desk, impl Fn(&mut Desk, f64)) {
    payroll_in("Total @ euros in all.", role_reads_it)
}

fn payroll_in(text: &str, role_reads_it: bool) -> (Desk, impl Fn(&mut Desk, f64)) {
    let mut desk = Desk::new(text, Template::CanEdit);
    let secrets = area(&mut desk.w, "Secrets");
    let table = table_in_area(&mut desk.w, &secrets, "Pay");
    let amount = field(&mut desk.w, &table, "Amount", FieldKind::Number);
    let paid = filled_row(&mut desk.w, &table, &amount, Cell::Number(4711.));
    let formula = format!("SUM({{{table}.{amount}}})");
    desk.calculates('@', &formula);
    desk.calculates('%', &format!("{formula} * 1"));
    let areas = desk.w.areas().unwrap().into_iter();
    let areas = areas.filter(|area| role_reads_it || area.id != secrets);
    let grants = areas.map(|area| grant(Target::Area(area.id), EDIT));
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
fn a_search_finds_and_shows_the_text_as_the_role_may_read_it() {
    let finds = |desk: &mut Desk, words: &str| {
        let asked = json!({"search": words});
        let found = desk.w.cli(desk.agent.clone(), "pages", asked).unwrap().0;
        assert!(found.get("complete").is_none(), "{words}");
        let pages = found["pages"].as_array().unwrap().iter();
        let texts = pages.map(|page| page["text"].as_str().unwrap().to_owned());
        texts.collect::<Vec<_>>()
    };
    let (mut desk, pay) = payroll(false);
    for (value, next) in [("4711", 5000.), ("5000", 4711.)] {
        for guess in [value, &value[..2], &format!("total {value}")] {
            assert!(finds(&mut desk, guess).is_empty(), "{guess}");
        }
        assert_eq!(
            finds(&mut desk, "tot EUROS"),
            ["Total hidden euros in all."]
        );
        let owned = desk.w.search(value, liquid_core::Found::Text, 10).unwrap();
        assert!(owned[0].text.contains(value), "{owned:?}");
        pay(&mut desk, next);
    }
    let (mut desk, _) = payroll(true);
    assert_eq!(finds(&mut desk, "4711"), ["Total 4711 euros in all."]);
    let (mut desk, _) = payroll_in("Total net@gross hidden costs.", false);
    for part in ["hi", "hidden", "net", "costs"] {
        let shown = ["Total nethiddengross hidden costs."];
        assert_eq!(finds(&mut desk, part), shown, "{part}");
    }
    assert!(finds(&mut desk, "gross").is_empty());
}

#[test]
fn a_search_tells_nothing_of_a_value_the_role_cannot_read() {
    for (value, other) in [("\"High\"", "\"Low\""), ("\"Hidden\"", "\"—\"")] {
        let mut desk = Desk::new("Status @ now.", Template::CanEdit);
        let secrets = area(&mut desk.w, "Secrets");
        let table = table_in_area(&mut desk.w, &secrets, "Pay");
        let amount = field(&mut desk.w, &table, "Amount", FieldKind::Number);
        let paid = filled_row(&mut desk.w, &table, &amount, Cell::Number(1.));
        let total = format!("SUM({{{table}.{amount}}})");
        desk.calculates('@', &format!("IF({total} > 100, {value}, {other})"));
        let areas = desk.w.areas().unwrap().into_iter();
        let areas = areas.filter(|area| area.id != secrets);
        let grants = areas.map(|area| grant(Target::Area(area.id), EDIT));
        let narrow = role(&mut desk.w, grants.collect(), Sensitive::ALL.into());
        allow_role(&mut desk.w, narrow);
        for euros in [2., 500.] {
            set_cell(&mut desk.w, &table, &paid, &amount, Cell::Number(euros));
            for part in ["h", "hi", "hidden", "low"] {
                let asked = json!({"search": part});
                let found = desk.w.cli(desk.agent.clone(), "pages", asked).unwrap().0;
                assert_eq!(found["pages"], json!([]), "{value} {euros} {part}");
            }
        }
    }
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

    let mut desk = Desk::new("```\nls\n```", Template::CanEdit);
    let (version, _) = desk.read();
    desk.edit(&version, &[("", "---\n\nNew\n\n---\n\nOne")])
        .unwrap();
    let shown: Vec<String> = paragraphs(&mut desk).iter().map(Paragraph::text).collect();
    assert!(!shown.iter().any(|text| text.contains("---")), "{shown:?}");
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
fn long_paragraphs_with_new_text_above_them_keep_their_ids() {
    let words =
        |from: usize| -> Vec<String> { (from..from + 110).map(|at| format!("word{at}")).collect() };
    let mut lines: Vec<Vec<String>> = (0..20).map(|at| words(at * 110)).collect();
    let text = |lines: &[Vec<String>]| {
        let lines: Vec<String> = lines.iter().map(|line| line.join(" ")).collect();
        lines.join("\n\n")
    };
    let old = text(&lines);
    let mut desk = Desk::new(&old, Template::CanEdit);
    let ids = |desk: &mut Desk| -> Vec<_> {
        let known = paragraphs(desk).into_iter();
        known.map(|known| known.id).collect()
    };
    let before = ids(&mut desk);
    for line in &mut lines {
        line[0] = "First".into();
    }
    let new = format!("New intro.\n\n{}", text(&lines));
    let (version, _) = desk.read();
    desk.edit(&version, &[(&old, &new)]).unwrap();
    assert_eq!(ids(&mut desk)[1..], before);
}

#[test]
fn a_proposal_tells_which_parts_of_a_text_are_calculated_and_how_they_are_marked() {
    let mut desk = Desk::new("Total @ euros.", Template::CanSuggest);
    desk.calculates('@', "40 + 2");
    let (version, read) = desk.read();
    let total = link(&read, 0);
    let id = &total[total.rfind('/').unwrap() + 1..total.len() - 1];
    for (new, after, at) in [
        (format!("due <liquid://value/{id}>"), "due 42", 4),
        (format!("due [`7`](liquid://value/{id})"), "due `42`", 5),
        (format!("due [**7**](liquid://value/{id})"), "due **42**", 6),
    ] {
        let done = desk.edit(&version, &[(&total, &new)]).unwrap();
        let proposal = ProposalId::parse(done["proposal"].as_str().unwrap()).unwrap();
        let change = desk
            .w
            .proposed_changes(&proposal)
            .unwrap()
            .changes
            .remove(0);
        let shown = (change.before.as_deref(), change.after.as_deref());
        assert_eq!(shown, (Some("42"), Some(after)));
        let parts = [change.values_before, change.values_after];
        let parts = parts.map(|values| {
            let ends = values.iter().map(|part| (part.start, part.end));
            ends.collect::<Vec<_>>()
        });
        assert_eq!(parts, [vec![(0, 2)], vec![(at, at + 2)]]);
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
    let mark = TextMark::Link(address);
    let marked = SectionEdit::Mark {
        start: at,
        end: at + 3,
        mark,
    };
    let typed = letters(at + 9, 0, &format!(" {total}"));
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
    filled_row(&mut desk.w, &costs, &note, Cell::Text(total.clone()));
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
    for new in [a_link, total] {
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
fn a_passage_the_page_holds_twice_is_refused_even_overlapping_or_in_a_cell() {
    let mut desk = Desk::new("TBD\n\n- x\n- x\n- b", Template::CanEdit);
    let (version, _) = desk.read();
    let failure = desk.edit(&version, &[("\n- x\n", "\n")]).unwrap_err();
    assert_eq!(failure.code, "ambiguous");

    let page = desk.page.clone();
    let (costs, _) = table(&mut desk.w, &page, "Costs");
    let note = field(&mut desk.w, &costs, "Note", FieldKind::Text);
    let first = row(&mut desk.w, &costs);
    set_cell(&mut desk.w, &costs, &first, &note, Cell::Text("TBD".into()));
    let (version, _) = desk.read();
    assert!(desk.edit(&version, &[("TBD", "Done")]).is_err());
}

#[test]
fn an_empty_last_paragraph_takes_new_text_unless_a_person_changed_it_since() {
    let mut desk = Desk::new("One\n\nTwo", Template::CanEdit);
    let (version, _) = desk.read();
    let block = desk.sections().remove(0);
    let gone = splice(&desk.page, &block, 5, 3, "");
    apply(&mut desk.w, gone).unwrap();
    let blank = paragraphs(&mut desk).pop().unwrap();
    desk.edit(&version, &[("", "- New")]).unwrap();
    assert!(paragraphs(&mut desk).contains(&blank));

    let mut desk = Desk::new("One", Template::CanEdit);
    let block = desk.sections().remove(0);
    let style = TextStyle::Paragraph;
    desk.edits(&block, vec![SectionEdit::Append { style }]);
    let (version, _) = desk.read();
    desk.edit(&version, &[("", "Two")]).unwrap();
    assert_eq!(paragraphs(&mut desk).len(), 2);
}

#[test]
fn a_text_that_does_not_fit_the_page_never_waits_for_a_person() {
    let mut desk = Desk::new("Total @ euros.", Template::CanSuggest);
    desk.calculates('@', "40 + 2");
    let (version, read) = desk.read();
    let total = link(&read, 0);
    let code = format!("`{total}`");
    let failure = desk.edit(&version, &[(&*total, &*code)]).unwrap_err();
    assert_eq!(failure.code, "refused");
}

#[test]
fn an_agent_writes_changes_and_removes_callouts_as_github_writes_them() {
    let note = "> [!NOTE]\n> Two are open.\n>\n> - Ask Jonas";
    for (text, old, new) in [
        (
            "Two are open.\n\n- Ask Jonas",
            "Two are open.\n\n- Ask Jonas",
            note,
        ),
        (note, note, "Two are open.\n\n- Ask Jonas"),
        (note, "NOTE", "WARNING"),
        (note, "Two are", "None is"),
        (note, "> - Ask Jonas", "> - Ask Jonas\n>\n> Soon."),
        (note, "Ask Jonas", "Ask Jonas\n\nSoon."),
        (note, ">\n> - Ask", "\n> [!NOTE]\n> - Ask"),
        (note, "Two are open.\n>\n> ", ""),
        ("End.", "End.", "Above\n\n> [!TIP]\n> End."),
        ("End.", "End.", "> [!TIP]\n> A\n\n> [!TIP]\n> B\n\nEnd."),
    ] {
        let mut desk = Desk::new(text, Template::CanEdit);
        let (version, read) = desk.read();
        desk.edit(&version, &[(old, new)]).unwrap();
        assert_eq!(desk.read().1, read.replacen(old, new, 1), "{new:?}");
    }
}

#[test]
fn a_search_drops_a_match_when_only_its_calculated_value_becomes_hidden() {
    let text = ["Total @ euros."; 19].join("\n\n---\n\n");
    let (mut desk, _) = payroll_in(&text, true);
    let args = json!({"search": "4711"});
    let mut search = desk.w.page_search(&desk.agent, &args).unwrap().unwrap();
    assert_eq!(desk.w.search_on(&mut search).unwrap(), None);
    let grants = vec![grant(Target::Page(desk.page.clone()), READ)];
    let role = desk
        .w
        .roles()
        .unwrap()
        .into_iter()
        .find(|r| r.setup.name == "Narrow")
        .unwrap();
    let setup = liquid_core::RoleSetup {
        grants,
        ..role.setup
    };
    apply(
        &mut desk.w,
        Mutation::SetRole {
            role: role.id,
            setup,
        },
    )
    .unwrap();
    assert!(desk.read().1.contains("hidden"));
    let expected = desk.w.cli(desk.agent.clone(), "pages", args).unwrap().0;
    assert_eq!(expected, json!({"pages": []}));
    loop {
        if let Some(answer) = desk.w.search_on(&mut search).unwrap() {
            assert_eq!(answer, expected);
            break;
        }
    }
}

#[test]
fn reading_and_writing_markdown_preserves_links_and_plain_text() {
    let plain = "Trip A_B costs $5 (tax included), 2 * 3 = 6 & more.";
    let url = "https://example.org/a)b c";
    let mut desk = Desk::new(
        &format!("{plain} [Guide](<{url}>)\n\n| Code |\n| --- |\n| \\*123\\* |"),
        Template::CanEdit,
    );
    let (version, text) = desk.read();
    let passage = text.lines().find(|line| line.contains(plain)).unwrap();
    assert_eq!(
        desk.edit(&version, &[(passage, passage)]).unwrap_err().code,
        "no_change"
    );
    assert_eq!(desk.read(), (version.clone(), text.clone()));
    desk.edit(&version, &[("Trip", "Route")]).unwrap();
    assert_eq!(desk.read().1, text.replace("Trip", "Route"));
    let parsed = liquid_core::parse_markdown(passage);
    let [liquid_core::MarkdownItem::Line(line)] = &parsed[..] else {
        panic!("{passage}");
    };
    let link = TextMark::Link(url.into());
    assert!(line.runs.iter().any(|(_, marks)| marks.contains(&link)));
}
