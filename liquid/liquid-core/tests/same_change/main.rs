#![allow(clippy::unwrap_used)]

#[path = "../common/allocated.rs"]
mod allocated;
mod apps;
mod blocks;
mod capabilities;
mod cells;
#[path = "../common/mod.rs"]
mod common;
mod history;
mod pages;
mod texts;
mod views;

use std::collections::BTreeSet;

use allocated::{ASKED, Counting, asked};
use common::change::{change, change_of, made, pair, same};
use common::*;
use liquid_core::{
    AreaId, BlockId, CommentId, Created, Error, FieldId, FieldKind, Mutation as M, OptionId,
    PageId, RowId, SectionEdit, TabId, ViewId,
};

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const TIMES: usize = 110;
const MOST: usize = 3;
const NEW_THINGS: &[&str] = &[
    "CreateArea",
    "AddSource",
    "ImportMarkdown",
    "DuplicatePage",
    "CreatePageFrom",
    "EditTemplate",
    "InsertTemplate",
    "CopyBlock",
    "PasteMarkdown",
    "AddMediaBlock",
    "AddCalculationBlock",
    "AddWhiteboardBlock",
    "AddConversationBlock",
    "TurnIntoCode",
    "TurnIntoText",
    "TurnIntoMath",
    "CreateApp",
    "AddAppView",
    "AddDatabaseBlock",
    "AddTableBlock",
    "ImportTables",
    "PasteTable",
    "DuplicateTable",
    "AddTableView",
    "AddColumn",
    "AddViewRow",
    "AddIdField",
    "SetFirstCell",
    "AddRepositories",
    "CreateCapabilities",
    "NewInstruction",
    "NewMcpServer",
    "AddSkillFile",
];
const EARLIER_NAMES: &[&str] = &[
    "SetViewFilter",
    "SetViewSort",
    "SetWhiteboardStyle",
    "EditWhiteboard",
];
const ONE_TIME: &[&str] = &[
    "RemoveSource",
    "SetTemplateTables",
    "StartPagesAgain",
    "LeaveAutomationsOff",
    "UnlinkAgentGrants",
    "SetOutsideRow",
    "StartCapabilities",
    "TakeOver",
    "FollowRepositoryRename",
    "SetAppDraftAsset",
    "ApplyAppDraft",
    "RestoreAppVersion",
    "BindAppConnection",
    "UnbindAppConnection",
];

type Group = fn(&mut Repeated);
type Turn<'a> = Box<dyn Fn(usize, Option<&Created>) -> M + 'a>;

struct Things {
    w: Workspace,
    area: AreaId,
    page: PageId,
    other: PageId,
    section: BlockId,
    shown: ViewId,
    below: ViewId,
    table: BlockId,
    projects: BlockId,
    view: ViewId,
    tab: TabId,
    joined: ViewId,
    title: FieldId,
    status: FieldId,
    options: [OptionId; 2],
    theirs: FieldId,
    number: FieldId,
    cost: FieldId,
    date: FieldId,
    link: FieldId,
    formula: FieldId,
    ids: FieldId,
    rows: Vec<RowId>,
    comment: CommentId,
}

impl Things {
    fn new() -> Self {
        let (mut w, area, page) = private_page("Main");
        let other = common::page(&mut w, &area, "Other");
        let (section, shown) = common::section(&mut w, &page, None, "Some words about the plan");
        let (_, below) = common::section(&mut w, &page, Some(&shown), "And some more");
        let (projects, _) = common::table(&mut w, &page, "Projects");
        let (table, view) = common::table(&mut w, &page, "Tickets");
        let title = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let [theirs, status] =
            [&projects, &table].map(|table| field(&mut w, table, "Status", FieldKind::Select));
        let options = ["Open", "Done"].map(|name| option(&mut w, &table, &status, name));
        let number = field(&mut w, &table, "Amount", FieldKind::Number);
        let cost = field(&mut w, &table, "Cost", FieldKind::Number);
        let date = field(&mut w, &table, "Due", FieldKind::Date);
        let link = field(&mut w, &table, "Project", FieldKind::Link);
        let formula = field(&mut w, &table, "Twice", FieldKind::Formula);
        let ids = give_ids(&mut w, &table, "APP");
        let rows = (0..8).map(|_| row(&mut w, &table)).collect();
        let joined = M::AddTableView {
            page: page.clone(),
            after: None,
            table: table.clone(),
            title: "Both".into(),
            tabs: Vec::new(),
        };
        let (_, joined) = block(&mut w, joined);
        let tables = M::SetViewTables {
            page: page.clone(),
            view: joined.clone(),
            tables: vec![table.clone(), projects.clone()],
        };
        apply(&mut w, tables).unwrap();
        let (total, _) = common::section(&mut w, &other, None, "Total: ");
        let value = SectionEdit::Value {
            at: 8,
            formula: format!("SUM({{{table}.{cost}}})"),
        };
        apply(&mut w, edit(&other, &total, value)).unwrap();
        let tab = w.view(&page, &view).unwrap().unwrap().tabs[0].id.clone();
        let Created::Comment(comment) = created(&mut w, comment_on(&page)) else {
            panic!("a comment")
        };
        Self {
            w,
            area,
            page,
            other,
            section,
            shown,
            below,
            table,
            projects,
            view,
            tab,
            joined,
            title,
            status,
            options,
            theirs,
            number,
            cost,
            date,
            link,
            formula,
            ids,
            rows,
            comment,
        }
    }
}

fn edit(page: &PageId, block: &BlockId, edit: SectionEdit) -> M {
    M::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![edit],
    }
}

fn comment_on(page: &PageId) -> M {
    M::AddComment {
        page: page.clone(),
        text: "please look".into(),
        answers: None,
        id: None,
    }
}

fn kind(mutation: &M) -> String {
    match serde_json::to_value(mutation).unwrap() {
        serde_json::Value::Object(tagged) => tagged.keys().next().unwrap().clone(),
        tag => tag.as_str().unwrap().into(),
    }
}

fn typical(mut costs: Vec<usize>) -> usize {
    costs.sort_unstable();
    costs[costs.len() / 2]
}

struct Repeated {
    times: usize,
    with_apps: bool,
    kinds: BTreeSet<String>,
    slower: Vec<String>,
}

impl Repeated {
    fn of(times: usize, group: Group) -> Self {
        let mut repeated = Self {
            times,
            with_apps: false,
            kinds: BTreeSet::new(),
            slower: Vec::new(),
        };
        group(&mut repeated);
        repeated
    }

    fn run(
        &mut self,
        w: &mut Workspace,
        name: &str,
        turn: &mut dyn FnMut(&mut Workspace, usize) -> Result<bool, Error>,
    ) {
        let (mut costs, mut back) = (Vec::new(), Vec::new());
        for at in 0..self.times {
            let (changed, cost) = asked(|| turn(w, at));
            match changed {
                Ok(true) => costs.push(cost),
                Ok(false) if at < 2 => continue,
                other => return self.slower.push(format!("{name}, {at}: {other:?}")),
            }
            if self.times == TIMES && (10..14).contains(&(at % (TIMES - 20))) {
                let (_, cost) = asked(|| {
                    w.undo(&owner()).unwrap().unwrap();
                    w.redo(&owner()).unwrap().unwrap();
                });
                back.push(cost);
            }
        }
        if self.times < TIMES {
            return;
        }
        let late = costs.split_off(costs.len() - 10);
        let undone_late = back.split_off(back.len() / 2);
        let ways = [
            ("done", costs[4..14].to_vec(), late),
            ("undone", back, undone_late),
        ];
        for (way, first, last) in ways {
            let (first, last) = (typical(first), typical(last));
            if last > first * MOST {
                let said = format!("{name}, {way}: {first} bytes, then {last}");
                self.slower.push(said);
            }
        }
    }

    fn all(&mut self, w: Workspace, turns: Vec<(&str, Turn)>) {
        let store = w.into_store();
        for (name, turn) in turns {
            let mut w = Workspace::open(store.clone()).unwrap();
            if self.with_apps {
                run_apps(&mut w);
            }
            let mut made = None;
            let mut kinds = BTreeSet::new();
            self.run(&mut w, name, &mut |w, at| {
                let before = ASKED.get();
                let mutation = turn(at, made.as_ref());
                ASKED.set(before);
                if at < 2 {
                    kinds.insert(kind(&mutation));
                }
                let applied = match apply(w, mutation) {
                    Err(Error::NoChange) => return Ok(false),
                    applied => applied?,
                };
                made = applied.created.or(made.take());
                Ok(true)
            });
            self.kinds.extend(kinds);
        }
    }
}

fn every_kind() -> BTreeSet<String> {
    let refused = serde_json::from_str::<M>("\"\"").unwrap_err().to_string();
    let (_, kinds) = refused.split_once("expected one of ").unwrap();
    kinds
        .split('`')
        .skip(1)
        .step_by(2)
        .map(Into::into)
        .collect()
}

fn one_of<T: Clone>(at: usize, of: [T; 2]) -> T {
    of[at % 2].clone()
}

const GROUPS: &[Group] = &[
    texts::texts,
    texts::read_and_edited,
    cells::cells,
    cells::fields,
    views::views,
    blocks::blocks,
    pages::pages,
    capabilities::capabilities,
    apps::apps,
];

fn costs_the_same_each_time(group: Group) {
    let slower = Repeated::of(TIMES, group).slower;
    assert!(slower.is_empty(), "after {TIMES} times: {slower:#?}");
}

#[test]
fn texts_cost_the_same_however_often_they_changed() {
    costs_the_same_each_time(texts::texts);
}

#[test]
fn a_page_edited_by_an_agent_costs_the_same_however_often_it_changed() {
    costs_the_same_each_time(texts::read_and_edited);
}

#[test]
fn cells_and_rows_cost_the_same_however_often_they_changed() {
    costs_the_same_each_time(cells::cells);
}

#[test]
fn fields_and_tables_cost_the_same_however_often_they_changed() {
    costs_the_same_each_time(cells::fields);
}

#[test]
fn views_cost_the_same_however_often_they_changed() {
    costs_the_same_each_time(views::views);
}

#[test]
fn blocks_cost_the_same_however_often_they_changed() {
    costs_the_same_each_time(blocks::blocks);
}

#[test]
fn pages_cost_the_same_however_often_they_changed() {
    costs_the_same_each_time(pages::pages);
}

#[test]
fn capabilities_cost_the_same_however_often_they_changed() {
    costs_the_same_each_time(capabilities::capabilities);
}

#[test]
fn apps_cost_the_same_however_often_they_changed() {
    costs_the_same_each_time(apps::apps);
}

#[test]
fn every_kind_of_change_is_made_again_here() {
    let done = GROUPS.iter().map(|group| Repeated::of(2, *group));
    let (mut kinds, mut refused) = (BTreeSet::new(), Vec::new());
    for group in done {
        kinds.extend(group.kinds);
        refused.extend(group.slower);
    }
    assert!(refused.is_empty(), "{refused:#?}");
    let known = [NEW_THINGS, ONE_TIME, EARLIER_NAMES].concat();
    kinds.extend(known.into_iter().map(Into::into));
    assert_eq!(kinds, every_kind());
}
