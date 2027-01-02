use serde_json::json;

use super::commands::{agent, page_in, role};
use super::*;
use crate::{Changed, SectionEdit, TextMark};

fn mark(page: &PageId, block: &BlockId, (start, end): (usize, usize), to: &PageId) -> Mutation {
    Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![SectionEdit::Mark {
            start,
            end,
            mark: TextMark::Link(format!("liquid://page/{to}")),
        }],
    }
}

fn links(w: &mut Workspace<Flaky>, from: &PageId, text: &str, to: &PageId) -> BlockId {
    let (block, _) = add_text(w, from, None, text);
    let at = text.find("prices").unwrap();
    apply(w, mark(from, &block, (at + 1, at + 7), to)).unwrap();
    block
}

fn comments(w: &mut Workspace<Flaky>, page: &PageId, text: String) {
    let add = Mutation::AddComment {
        page: page.clone(),
        text,
        answers: None,
        id: None,
    };
    apply(w, add).unwrap();
}

struct Shop {
    w: Workspace<Flaky>,
    area: AreaId,
    prices: PageId,
    sources: Vec<PageId>,
}

fn shop() -> Shop {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, prices) = new_page(&mut w);
    let mut sources = Vec::new();
    for title in ["Rollout", "meeting", "Answers"] {
        let page = page_in(&mut w, &area, title);
        links(&mut w, &page, "Second prices.", &prices);
        links(&mut w, &page, "First prices.", &prices);
        sources.push(page);
    }
    Shop {
        w,
        area,
        prices,
        sources,
    }
}

#[test]
fn a_count_of_links_agrees_with_the_list_of_each_reader() {
    let Shop {
        mut w,
        area,
        prices,
        sources,
    } = shop();
    comments(
        &mut w,
        &sources[0],
        format!("See [these](liquid://page/{prices})."),
    );
    comments(&mut w, &sources[0], format!("The id is {prices}."));
    let mut w = Workspace::open(w.into_store()).unwrap();
    w.pages(&area).unwrap();
    let owner = Permission::Owner;
    assert_eq!(w.linked_from(&owner, &prices, 0, 0).unwrap().count, 4);
    assert_eq!(w.linked_from(&owner, &prices, 0, 9).unwrap().links.len(), 4);

    let table = new_table(&mut w, &area, "Orders");
    let row = id_of!(Row, created(&mut w, new_row(&table, Vec::new())));
    let page = w.row_page(&table, &row).unwrap();
    links(&mut w, &page, "See prices.", &prices);
    without_table_hint(&mut w, &page);
    let grants = vec![
        Target::Page(prices.clone()),
        Target::Page(sources[1].clone()),
        Target::Table(table),
    ];
    let reader = Permission::Role(role(&mut w, grants));
    let found = w.linked_from(&reader, &prices, 0, 9).unwrap();
    assert_eq!((found.count, found.links.len()), (2, 2));
    assert!(found.links.iter().any(|link| link.context == "Orders"));
    assert_eq!(w.linked_from(&reader, &prices, 0, 0).unwrap().count, 2);
}

#[test]
fn links_stand_by_title_and_show_the_first_sentence_of_the_page_in_steps() {
    let Shop {
        mut w,
        prices,
        sources,
        ..
    } = shop();
    let long = format!("{} prices {}", "before ".repeat(100), "after ".repeat(100));
    links(&mut w, &sources[2], &long, &prices);
    let scribe = agent(&mut w, Template::CanView.id());
    let read = |w: &mut Workspace<Flaky>, cursor: Option<&str>| {
        let args = json!({
            "page": prices.to_string(), "linked-from": true, "limit": 2, "cursor": cursor,
        });
        w.cli(scribe.clone(), "page read", args).unwrap().0
    };
    let first = read(&mut w, None);
    assert_eq!(
        (&first["count"], &first["cursor"]),
        (&json!(3), &json!("2"))
    );
    let shown = &first["linked_from"];
    assert_eq!(
        [&shown[0]["title"], &shown[1]["title"]],
        ["Answers", "meeting"]
    );
    let sentence = shown[0]["sentence"].as_str().unwrap();
    assert!(sentence.starts_with('…') && sentence.ends_with('…') && sentence.contains("prices"));
    assert!(sentence.chars().count() <= 202, "{sentence}");
    assert_eq!(shown[1]["sentence"], "First prices.");
    let rest = read(&mut w, Some("2"));
    assert_eq!(rest["linked_from"].as_array().unwrap().len(), 1);
    assert_eq!(rest["cursor"], json!(null));
}

#[test]
fn a_source_that_cannot_be_read_is_left_out_without_a_word() {
    let Shop {
        mut w,
        prices,
        sources,
        ..
    } = shop();
    let Created::Area(closed) = created(
        &mut w,
        Mutation::CreateArea {
            id: None,
            name: "Closed".into(),
        },
    ) else {
        panic!("an Area")
    };
    let secret = page_in(&mut w, &closed, "Secret");
    links(&mut w, &secret, "Secret prices.", &prices);
    let scribe = agent(&mut w, Template::CanView.id());
    let targets = [&prices, &sources[0], &sources[1]];
    let narrow = role(
        &mut w,
        targets.map(|page| Target::Page(page.clone())).to_vec(),
    );
    let mut store = w.into_store();
    for (damaged, role, left) in [
        (Document::Page(sources[0].clone()), None, 3),
        (Document::Area(closed), Some(narrow), 2),
    ] {
        store.unreadable = Some(damaged);
        let mut w = Workspace::open(store).unwrap();
        let actor = match role {
            Some(role) => agent(&mut w, role),
            None => scribe.clone(),
        };
        let args = json!({"page": prices.to_string(), "linked-from": true});
        let (answer, _) = w.cli(actor, "page read", args).unwrap();
        let shown = answer["linked_from"].as_array().unwrap();
        assert_eq!(shown.len(), left, "{answer}");
        let folded = w.linked_from(&Permission::Owner, &prices, 0, 0).unwrap();
        assert_eq!((&answer["count"], folded.count), (&json!(left), 3));
        store = w.into_store();
    }
}

#[test]
fn a_change_tells_only_the_pages_whose_links_it_may_touch() {
    let Shop {
        mut w,
        area,
        prices,
        sources,
    } = shop();
    let plain = page_in(&mut w, &area, "Plain");
    let told = |changed: Vec<Changed>| {
        let mut linked = changed.into_iter();
        linked.any(|changed| changed == Changed::LinkedFrom(prices.clone()))
    };
    let typed = |page: &PageId, block: &BlockId| Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![SectionEdit::Insert {
            at: 1,
            text: "Now ".into(),
            marks: Vec::new(),
        }],
    };
    let (block, _) = add_text(&mut w, &plain, None, "Nothing here.");
    assert!(!told(apply(&mut w, typed(&plain, &block)).unwrap().changed));
    assert!(told(
        apply(&mut w, mark(&plain, &block, (1, 4), &prices))
            .unwrap()
            .changed
    ));
    assert!(told(apply(&mut w, typed(&plain, &block)).unwrap().changed));
    let delete = Mutation::DeletePage {
        page: sources[0].clone(),
    };
    assert!(told(apply(&mut w, delete).unwrap().changed));
}

#[test]
fn repeated_mentions_count_once_and_use_the_visible_title_but_the_stored_offset() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, source) = new_page(&mut w);
    let first = page_in(&mut w, &area, "First");
    let prices = page_in(&mut w, &area, "Prices");
    let (block, _) = add_text(&mut w, &source, None, "See  and  or .");
    let mention = |at, page: &PageId| SectionEdit::Insert {
        at,
        text: crate::section::VALUE.into(),
        marks: vec![TextMark::mention(format!("page:{page}"))],
    };
    let write = Mutation::EditSection {
        page: source.clone(),
        block,
        edits: vec![
            mention(14, &prices),
            mention(10, &prices),
            mention(5, &first),
        ],
    };
    apply(&mut w, write).unwrap();
    let owner = Permission::Owner;
    assert_eq!(w.linked_from(&owner, &prices, 0, 0).unwrap().count, 1);
    let listed = w.linked_from(&owner, &prices, 0, 5).unwrap();
    let [link] = listed.links.as_slice() else {
        panic!("one source")
    };
    assert_eq!(link.sentence, "See First and Prices or Prices.");
    assert_eq!((link.start, link.end, link.offset), (14, 20, 10));
    let grants = vec![Target::Page(source), Target::Page(prices.clone())];
    let restricted = Permission::Role(role(&mut w, grants));
    let listed = w.linked_from(&restricted, &prices, 0, 5).unwrap();
    assert_eq!(listed.links[0].sentence, "See hidden and Prices or Prices.");
}

#[test]
fn comment_table_cells_keep_links_but_ignore_code() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, source) = new_page(&mut w);
    let target = page_in(&mut w, &area, "Draft");
    let url = format!("liquid://page/{target}");
    comments(
        &mut w,
        &source,
        format!("| Task | Due |\n| --- | --- |\n| [Draft]({url}) | Friday |"),
    );
    comments(&mut w, &source, format!("| Code |\n| --- |\n| `{url}` |"));
    comments(
        &mut w,
        &source,
        format!("https://example.org/[Draft]({url})/@Builder https://example.org/{url}"),
    );
    let listed = w.linked_from(&Permission::Owner, &target, 0, 5).unwrap();
    assert_eq!(listed.count, 1);
    assert!(listed.links[0].sentence.contains("Draft"));
}

#[test]
fn a_comment_lists_a_page_mention_once_and_keeps_its_punctuation() {
    let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, source) = new_page(&mut w);
    let prices = page_in(&mut w, &area, "Prices");
    let url = format!("liquid://page/{prices}");
    let other = page_in(&mut w, &area, "Budget");
    let text = format!("See {url}, then {url} and liquid://page/{other}.");
    comments(&mut w, &source, text);
    comments(&mut w, &source, format!("Code: `{url}`"));
    let listed = w.linked_from(&Permission::Owner, &prices, 0, 5).unwrap();
    assert_eq!(listed.count, 1);
    let [link] = listed.links.as_slice() else {
        panic!("one comment")
    };
    assert!(link.author.is_some());
    assert_eq!(link.sentence, "See Prices, then Prices and Budget.");
    assert_eq!((link.start, link.end), (4, 10));
    let grants = vec![Target::Page(source), Target::Page(prices.clone())];
    let restricted = Permission::Role(role(&mut w, grants));
    let listed = w.linked_from(&restricted, &prices, 0, 5).unwrap();
    assert_eq!(
        listed.links[0].sentence,
        "See Prices, then Prices and hidden."
    );
}
