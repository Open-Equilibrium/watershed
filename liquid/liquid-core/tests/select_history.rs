use std::collections::{BTreeMap, BTreeSet};

use crate::common;

use automerge::legacy::Key;
use automerge::{AutoCommit, ObjId, ROOT, ReadDoc};
use common::*;
use liquid_core::{
    Action, ActionId, Actor, Answer, Applied, Asking, AutomationSetup, BlockId,
    Cell::{self, *},
    Commit, Created, Document, Error, FieldId, FieldKind, Fill, FillLimit, MemoryStore,
    Mutation::{self, *},
    Operation, OptionId, Origin, PageId, Request, RowId, Step, Store, Template, Trigger,
    ValueChange,
};

struct Board {
    w: [Workspace; 3],
    page: PageId,
    table: BlockId,
    name: FieldId,
    field: FieldId,
    credits: [FieldId; 4],
    kind: FieldKind,
    options: Vec<OptionId>,
    row: RowId,
    other: RowId,
    agent: Actor,
    steps: Vec<ActionId>,
    minute: u64,
    went: Vec<ActionId>,
}

fn board(kind: FieldKind) -> Board {
    liquid_core::passed::on_this_thread(0);
    let (mut w, _, page) = private_page("Board");
    w.set_computer("Work Mac");
    let table = table(&mut w, &page, "Tickets").0;
    let name = first_field(&mut w, &table);
    let field = self::field(&mut w, &table, "Priority", kind);
    let names = ["High", "Low", "Later"].into_iter();
    let names = names.filter(|_| kind == FieldKind::Select);
    let options = names.map(|name| option(&mut w, &table, &field, name));
    let options: Vec<OptionId> = options.collect();
    let credits = [
        FieldKind::CreatedTime,
        FieldKind::CreatedBy,
        FieldKind::EditedTime,
        FieldKind::EditedBy,
    ];
    let credits = credits.map(|kind| self::field(&mut w, &table, "", kind));
    let other = row(&mut w, &table);
    if matches!(kind, FieldKind::Select | FieldKind::Checkbox) {
        let setup = AutomationSetup {
            name: "Triage".into(),
            trigger: Some(Trigger::RowAdded(table.clone())),
            conditions: Vec::new(),
            steps: vec![Step::Fill(Box::new(fill(&name, &field))).into()],
            outside: false,
        };
        let setup = Box::new(setup);
        let Created::Automation(automation) = created(&mut w, CreateAutomation { setup }) else {
            panic!("an Automation")
        };
        apply(
            &mut w,
            SetAutomationOn {
                automation,
                on: true,
            },
        )
        .unwrap();
    }
    let row = row_with(&mut w, &table, vec![(name.clone(), Text("Export".into()))]);
    let agent = scribe(&mut w, Template::CanManage);
    let store = w.into_store();
    Board {
        w: [(); 3].map(|()| Workspace::open(store.clone()).unwrap()),
        page,
        table,
        name,
        field,
        credits,
        kind,
        options,
        row,
        other,
        agent,
        steps: Vec::new(),
        minute: 0,
        went: Vec::new(),
    }
}

fn fill(name: &FieldId, field: &FieldId) -> Fill {
    Fill {
        read: vec![name.clone()],
        fill: vec![field.clone()],
        instruction: "High when customers wait".into(),
        like: 10,
        unsure: FillLimit::default(),
    }
}

fn number(digit: char) -> usize {
    digit.to_digit(36).unwrap() as usize
}

impl Board {
    fn copy(&mut self, at: usize) -> Workspace {
        let store = self.w[at].replace_store(MemoryStore::default());
        self.w[at].replace_store(store.clone());
        let mut copy = Workspace::open(store).unwrap();
        copy.set_computer("Work Mac");
        copy
    }

    fn join(&mut self, reversed: bool) {
        let mut all = [0, 1, 2].map(|at| self.copy(at));
        if reversed {
            all.reverse();
        }
        let [mut joined, others @ ..] = all;
        let mut documents = BTreeMap::new();
        for mut other in others {
            let mut store = joined.into_store();
            for action in other.history(None, usize::MAX).unwrap().iter().rev() {
                let _ = store.commit(&Commit {
                    action,
                    writes: Vec::new(),
                    index: Vec::new(),
                    redact: Vec::new(),
                });
                let changed = action.changes.iter().map(|(document, _)| document);
                documents.extend(changed.map(|document| (document.key(), document.clone())));
            }
            joined = Workspace::open(store).unwrap();
            for document in documents.values() {
                receive(&mut joined, &mut other, document);
            }
        }
        self.w[0] = joined;
        self.w = [(); 3].map(|()| self.copy(0));
    }

    fn value(&self, choice: &str) -> Cell {
        let Some(at) = choice.chars().next().map(number) else {
            return Empty;
        };
        match self.kind {
            FieldKind::Select => Select(self.options[at].clone()),
            FieldKind::Checkbox => Checkbox(at == 0),
            FieldKind::Number => Number(at as f64),
            _ => Text(at.to_string()),
        }
    }

    fn set(&self, row: &RowId, field: &FieldId, value: Cell) -> Mutation {
        cell_change(&self.table, row, field, value)
    }

    fn turn(&self, kind: FieldKind, several: bool) -> Mutation {
        SetFieldKind {
            block: self.table.clone(),
            field: self.field.clone(),
            kind,
            several,
        }
    }

    fn change(&self, add: &str, remove: &str) -> Mutation {
        let option = |at: char| self.options[number(at)].clone();
        let [add, remove] = [add, remove].map(|among| match among {
            "" => Empty,
            among => Options(among.chars().map(option).collect()),
        });
        let field = self.field.clone();
        ChangeValues {
            block: self.table.clone(),
            row: self.row.clone(),
            cells: Vec::new(),
            values: vec![ValueChange { field, add, remove }],
        }
    }

    fn answers(&mut self, at: usize, choice: usize) -> ActionId {
        let w = &mut self.w[at];
        let asks = w.asks().unwrap().into_iter();
        let ids: Vec<_> = asks.map(|waiting| waiting.id).collect();
        w.confirm_asks(&ids, &[]).unwrap();
        let Asking::Ask(question, _) = w.ask(&ids[0]).unwrap() else {
            panic!("a question")
        };
        let mut percents = vec![1; self.options.len().max(2)];
        percents[choice] = 101 - percents.len() as u8;
        let answer = Answer {
            percents,
            unsure: None,
        };
        w.answer(&ids[0], question, &[answer]).unwrap().unwrap();
        w.history(None, 1).unwrap().remove(0).id
    }

    fn act(&mut self, at: usize, step: char, on: &str) -> Result<ActionId, Error> {
        self.minute += 1;
        liquid_core::passed::on_this_thread(self.minute * 60_000);
        if step == 'f' {
            return Ok(self.answers(at, on.parse().unwrap()));
        }
        let applied = self.applies(at, step, on)?;
        self.went = applied
            .went
            .into_iter()
            .flat_map(|went| went.actions)
            .collect();
        Ok(applied.action)
    }

    fn applies(&mut self, at: usize, step: char, on: &str) -> Result<Applied, Error> {
        let chosen = || on.chars().map(|step| self.steps[number(step) - 1].clone());
        let mutation = match step {
            'p' | 'a' => self.set(&self.row, &self.field, self.value(on)),
            'e' => self.set(&self.other, &self.name, Text(self.steps.len().to_string())),
            'k' | 'K' => self.change(on, ""),
            'c' => self.change("", on),
            't' => self.turn(FieldKind::Text, false),
            's' | 'S' => self.turn(FieldKind::Select, step == 'S'),
            'b' => self.turn(FieldKind::Checkbox, false),
            'N' => self.turn(FieldKind::Number, false),
            'D' => RemoveRow {
                block: self.table.clone(),
                row: self.row.clone(),
            },
            'i' => self.set(&self.row, &self.field, Checkbox(true)),
            'q' => self.set(&self.row, &self.field, Number(7.)),
            'm' => SetCells {
                block: self.table.clone(),
                row: self.row.clone(),
                cells: vec![
                    (self.field.clone(), Empty),
                    (self.name.clone(), Text("Import".into())),
                ],
            },
            'h' => self.set(&self.row, &self.field, Text("High".into())),
            'w' | 'n' => SetFieldSeveral {
                block: self.table.clone(),
                field: self.field.clone(),
                several: step == 'w',
                rest: None,
            },
            'o' => RemoveOption {
                block: self.table.clone(),
                field: self.field.clone(),
                option: self.options[number(on.chars().next().unwrap())].clone(),
            },
            'v' => {
                let chosen: Vec<ActionId> = chosen().collect();
                return self.w[at].revert(&owner(), &chosen);
            }
            'r' => {
                let version = chosen().next().unwrap();
                return self.w[at].restore(&owner(), &self.page, &version);
            }
            'u' => return self.w[at].undo(&owner()).map(Option::unwrap),
            'd' => return self.w[at].redo(&owner()).map(Option::unwrap),
            _ => panic!("{step}"),
        };
        let (actor, origin) = match step {
            'a' | 'K' => (self.agent.clone(), Origin::Cli),
            _ => (owner(), Origin::Ui),
        };
        self.w[at].apply(Request {
            actor,
            origin,
            mutation,
        })
    }

    fn cell(&mut self, at: usize, row: &RowId) -> Cell {
        let rows = self.w[at].rows(&self.table, &all()).unwrap().rows;
        let row = rows.iter().find(|shown| shown.id == *row).unwrap();
        row.cell(&self.field).cloned().unwrap_or(Empty)
    }

    fn held(&mut self, at: usize) -> String {
        let mut copy = self.copy(at);
        let widen = SetFieldSeveral {
            block: self.table.clone(),
            field: self.field.clone(),
            several: true,
            rest: None,
        };
        let _ = apply(&mut copy, widen);
        let mut copy = std::mem::replace(&mut self.w[at], copy);
        let shown = self.cell(at, &self.row.clone());
        std::mem::swap(&mut self.w[at], &mut copy);
        let Options(held) = shown else {
            assert_eq!(shown, Empty);
            return String::new();
        };
        let at = |id| self.options.iter().position(|option| option == id);
        let shown = |id| at(id).map_or("?".into(), |at| at.to_string());
        held.iter().map(shown).collect()
    }

    fn is_persons(&mut self, at: usize) -> bool {
        if matches!(self.kind, FieldKind::Select | FieldKind::Checkbox) {
            let fill = fill(&self.name, &self.field);
            let asked = self.w[at].trial_ask(&self.table, &self.row, &fill);
            return asked.unwrap().is_some();
        }
        let table = Document::Table(self.table.clone());
        let chunks = self.copy(at).into_store().chunks(&table).unwrap();
        let doc = AutoCommit::load(&chunks.concat()).unwrap();
        let row = ["blocks", self.table.as_str(), "rows", self.row.as_str()];
        let below = |at, key: &&str| doc.get(&at, *key).unwrap().unwrap().1;
        let row = row.iter().fold(ROOT, below);
        let note = format!("not_sorted.{}/", self.field);
        doc.get(&row, note).unwrap().is_none()
    }

    fn shows_who_edited_last(&mut self, at: usize) -> bool {
        let table = Document::Table(self.table.clone());
        let mut copy = self.copy(at);
        let history = copy.history(None, usize::MAX).unwrap();
        let rows = copy.rows(&self.table, &all()).unwrap().rows;
        let row = rows.iter().find(|row| row.id == self.row).unwrap();
        let shown = self.credits.each_ref().map(|field| row.cell(field));
        let doc = AutoCommit::load(&copy.into_store().chunks(&table).unwrap().concat()).unwrap();
        let below = |at: ObjId, key: &str| doc.get(&at, key).unwrap().unwrap().1;
        let path = ["blocks", self.table.as_str(), "rows", self.row.as_str()];
        let entry = path.into_iter().fold(ROOT, below);
        let cells = below(entry.clone(), "cells");
        let edits = history.iter().filter(|action| {
            let hashes = action.changes.iter().filter(|(on, _)| *on == table);
            let mut changes = hashes.filter_map(|(_, hash)| doc.get_change_by_hash(hash));
            changes.any(|change| {
                let is_revert = matches!(
                    action.operation,
                    Operation::Revert { .. } | Operation::Restore { .. }
                );
                let mut wrote = change.decode().operations.into_iter();
                wrote.any(|wrote| {
                    let is_beside = matches!(&wrote.key, Key::Map(key)
                        if key.starts_with("ai.") || key.starts_with("not_sorted."));
                    let on = wrote.obj.to_string();
                    on == cells.to_string() || is_revert && is_beside && on == entry.to_string()
                })
            })
        });
        let counted = |action: &&Action| {
            !matches!(action.operation, Operation::Mutation(RemoveOption { .. }))
        };
        let mut edits: Vec<&Action> = edits.filter(counted).collect();
        edits.sort_by_key(|action| action.at);
        let credit = |action: &Action| {
            let time = jiff::Timestamp::from_millisecond(action.at).unwrap();
            let time = time.strftime("%Y-%m-%dT%H:%M[UTC]").to_string();
            let time = liquid_core::local_minute(&time).unwrap();
            let is_person = matches!(action.actor, Actor::Person(_));
            (format!("{time}[{}]", liquid_core::device_zone()), is_person)
        };
        let [first, last] = [edits[0], edits[edits.len() - 1]].map(credit);
        let is = |[time, by]: [Option<&Cell>; 2], (at, is_person): (String, bool)| {
            time == Some(&Date(at)) && (by == Some(&Text("You".into()))) == is_person
        };
        is([shown[0], shown[1]], first) && is([shown[2], shown[3]], last)
    }

    fn undone(&mut self) -> String {
        let entries = entries(&mut self.w[0]).into_iter();
        let undone = entries.filter(|entry| entry.undone);
        let undone: Vec<ActionId> = undone.flat_map(|entry| entry.actions).collect();
        let steps = self.steps.iter().zip('1'..);
        let steps = steps.filter(|(step, _)| undone.contains(step));
        steps.map(|(_, at)| at).collect()
    }

    fn plays(&mut self, line: &str, reversed: bool) {
        let kind = self.kind;
        for (place, token) in line.split_whitespace().enumerate() {
            let context = format!("{line} at {place} {token}, {kind:?} {reversed}");
            if token == "|" {
                self.join(reversed);
                continue;
            }
            if let Some(undone) = token.strip_prefix("undone") {
                assert_eq!(self.undone(), undone, "{context}");
                continue;
            }
            if let Some(went) = token.strip_prefix("went") {
                let named: String = self.went.iter().map(|id| self.digit(id)).collect();
                assert_eq!(named, went, "{context}");
                continue;
            }
            let at = "xyz".find(&token[..1]).unwrap();
            let step = token[1..].chars().next().unwrap();
            let on = &token[2..];
            match step {
                '=' => {
                    let choices = on.trim_end_matches(['p', 'a']);
                    if kind == FieldKind::Select {
                        assert_eq!(self.held(at), choices, "{context}");
                    } else {
                        let shown = self.cell(at, &self.row.clone());
                        assert_eq!(shown, self.value(choices), "{context}");
                    }
                    if on != choices {
                        assert_eq!(self.is_persons(at), on.ends_with('p'), "{context}");
                    }
                }
                '!' => {
                    let refused = self.act(at, 'v', on);
                    assert!(refused.is_err(), "{context}");
                }
                _ => {
                    let done = self.act(at, step, on);
                    let done = done.unwrap_or_else(|error| panic!("{error:?} {context}"));
                    self.steps.push(done);
                    if step != 'D' {
                        assert!(self.shows_who_edited_last(at), "{context}");
                    }
                }
            }
        }
    }
}

const ONE_VALUE: [&str; 23] = [
    "xe xa0 xp0 xv31 x=0a",
    "xa0 xp0 xv2 x=0a xa1 x=1a xv4 x=0a",
    "xa0 xp0 yp0 | xv2 x=0p yp | x=",
    "xa0 ya0 zp0 | xv1 x=0a xv3 x=0a xv2 x=",
    "xa0 xp0 xv2 x=0a xa xa0 x!3 x=0a",
    "xp1 | xp0 yp0 | xv2 x=0p xv3 x=1p xv4 x=0p",
    "xp0 yp0 | xv1 x=0p undone1 xv2 x= undone12 xv3 x=0p xu x=",
    "xa1 | xp0 yp0 | xv2 went x=0p xv3 went x=1a",
    "xa1 | xp0 yp0 | xv3 went x=0p xv2 went x=1a",
    "xp0 yp0 | xv1 yv2 | x=0p xp1 xv5 x=0p",
    "xp0 | xv1 yp | x= x!2 x=",
    "xp1 xa0 xp0 xe xv24 x=0p xv3 x=1p",
    "xa0 xp0 xe xv13 x=0p xv2 x= xv5 x=0p xu x=",
    "xa1 xp1 xe xp0 xv42 x=1a",
    "xa1 xp1 xe xp xv42 x=1a",
    "xe xp0 xp1 | yp0 | xr1 x= xu x=0p x!2 x=0p",
    "xa0 xp0 xr1 x=0a xv3 x=0p",
    "xp1 xp0 xt xu x=0p xv2 x=1p",
    "xa0 xv1 x= xv2 x=0a xv3 x= xv4 x=0a xu x= xd x=0a",
    "xp1 xe xp xa1 xr2 x=1p x!4 x=1p",
    "xp0 xp1 xD xv32 x=0p",
    "xu xp0 xp xv21 xv3 x=",
    "ya0 zp0 | yv1 xp1 | xv4 x=0p",
];

const TWO_VALUES: [&str; 26] = [
    "xa0 yp1 | xt xs x=0 xu xu x=01",
    "yp0 ya1 | xa2 yv21 | yv31 went y=",
    "xb xi xe xm xs x!2 x=",
    "xp1 xp0 yp0 | xv2 x=0p yp | x=",
    "xp1 yp0 | xp0 yp | xv3 x= yv4 y=0p",
    "xp2 | xp0 yp1 | xv23 x=2p xu x=01p xd x=2p",
    "xp0 yp1 | xo0 x=1p xv3 x=01p",
    "xf0 yp0 | xv2 x=0a xv3 x=0a xv1 x=0p",
    "xf0 yp0 | xv1 x=0p xv2 x=",
    "xf1 yp0 | x=01p xp1 x=1p xv3 x=01p xv2 x=1a",
    "yt xp1 | x= xv1 x=1p",
    "xp0 yp1 | xp1 xv3 x=01p xa1 x!4 x=1a",
    "xa0 xp0 yp1 | xp0 xv42 x=01a",
    "xa1 xa0 yp1 | xv2 x=1a xv1 x=1p",
    "xp0 yp1 | xa1 xv3 yp1 | x=01p xv4 x=1a",
    "xp0 yp1 | xw x=01 xc0 yp | x=",
    "xw | xk0 yk1 | x=01 xv2 x=1 xu x=01 xv3 x=0",
    "yp1 xp0 yp0 xp1 | xv43 x=01 xu x=01",
    "xw xp2 | xp0 yk0 | xv3 x=02 xu x=0",
    "xw xp2 | xk1 yp1 | xv4 x=12 xv5 x=1",
    "xw xk2 xk1 xt xS x!3 x=12 xu xu x=12 xu x=2",
    "xw xe xK0 xK0 xr2 x= xu xn x=0a",
    "xp2 xp1 xt xs x!2 xu xu x=1p xu x=2p",
    "xp0 xt xp xh xs x!1 x=0p",
    "xe xa0 xt xs x!2 xu xu x=0a xv2 x=",
    "xp0 xv1 | xv2 yp1 | x=01 xp1 x=1 xv5 x=01 xr3 x=0p x!6 x=0p",
];

#[test]
fn a_cell_holds_what_the_writes_that_still_count_leave() {
    for reversed in [false, true] {
        for kind in [
            FieldKind::Select,
            FieldKind::Checkbox,
            FieldKind::Text,
            FieldKind::Number,
        ] {
            let mut lines = ONE_VALUE.to_vec();
            if kind != FieldKind::Select {
                lines.retain(|line| !line.contains("xt"));
            }
            for line in lines {
                board(kind).plays(line, reversed);
            }
        }
        let mut turned = board(FieldKind::Text);
        turned.plays("xN xq yh | xv2", reversed);
        let row = turned.row.clone();
        assert_eq!(turned.cell(0, &row), Text("High".into()));
        board(FieldKind::Checkbox).plays("xf0 yp1 | x=1p xp0 xv3 x=1p", reversed);
        for line in TWO_VALUES {
            board(FieldKind::Select).plays(line, reversed);
        }
    }
}

#[test]
fn undoing_a_revert_brings_back_exactly_what_was_there() {
    for (line, reverted) in [
        ("xa1 | xp0 yp1 | xp xv4", "1"),
        ("ya1 | xv1 yp1 yv3 xp0 xp |", "6"),
    ] {
        for (kind, reversed) in [
            (FieldKind::Checkbox, false),
            (FieldKind::Checkbox, true),
            (FieldKind::Text, false),
            (FieldKind::Text, true),
        ] {
            let mut b = board(kind);
            b.plays(line, reversed);
            let was = b.state(0);
            b.act(0, 'v', reverted).unwrap();
            b.act(0, 'u', "").unwrap();
            assert_eq!(b.state(0), was, "{line} {kind:?} {reversed}");
        }
    }
}

#[test]
fn a_long_history_changes_nothing_a_revert_leads_to() {
    for between in [0, 1, 64, 130] {
        let mut b = board(FieldKind::Select);
        b.plays("xp0 xp xv2", false);
        for at in 0..between {
            let set = b.set(&b.other, &b.name, Text(at.to_string()));
            apply(&mut b.w[0], set).unwrap();
        }
        b.plays("xp xv4 xp xr1 x=0p x!5 x=0p", false);
    }
}

#[test]
fn of_choices_made_at_once_the_first_option_stands_over_the_other() {
    for (line, lost) in [
        ("xa0 yp1 |", 0),
        ("xa1 yp0 |", 1),
        ("xe xe xa0 yp1 |", 0),
        ("ye ye xa0 yp1 |", 0),
        ("xe xe xa1 yp0 |", 1),
        ("ye ye xa1 yp0 |", 1),
    ] {
        let mut b = board(FieldKind::Select);
        b.plays(line, false);
        let threads = b.w[0].changes_to_review(&b.page).unwrap();
        assert_eq!(threads[0].lines[0].lost, lost, "{line}");
    }
}

#[derive(Clone, Default)]
struct Wrote {
    seen: BTreeSet<usize>,
    choice: Option<usize>,
    by_agent: bool,
    reverted: Option<Vec<usize>>,
}

fn standing(wrote: &[Wrote], order: &[usize], covers: bool) -> Vec<usize> {
    let mut undone: BTreeSet<usize> = BTreeSet::new();
    for at in order.iter().rev() {
        if !undone.contains(at) {
            undone.extend(wrote[*at].reverted.iter().flatten());
        }
    }
    let (mut left, mut covered) = (Vec::new(), Vec::new());
    for at in order.iter().copied().collect::<BTreeSet<_>>() {
        let one = &wrote[at];
        if one.reverted.is_some() {
            continue;
        }
        if undone.contains(&at) {
            let seen = left.iter().filter(|held| one.seen.contains(held));
            covered.extend(seen.map(|held| (*held, at)));
            continue;
        }
        left.retain(|held| !one.seen.contains(held));
        left.extend(one.choice.map(|_| at));
    }
    let kept = |among: &[usize]| -> Vec<usize> {
        let stands_in = |at: usize| {
            let equal = |held: &&usize| wrote[**held].choice == wrote[at].choice;
            let apart =
                |held: &usize| !wrote[*held].seen.contains(&at) && !wrote[at].seen.contains(held);
            among.iter().filter(equal).any(apart)
        };
        let kept =
            |held: &usize| !covers || !covered.iter().any(|(of, by)| of == held && stands_in(*by));
        left.iter().copied().filter(kept).collect()
    };
    kept(&kept(&left))
}

fn left_by(wrote: &[Wrote], order: &[usize], covers: bool) -> BTreeMap<usize, bool> {
    let mut found = BTreeMap::new();
    for held in standing(wrote, order, covers) {
        *found.entry(wrote[held].choice.unwrap()).or_default() |= wrote[held].by_agent;
    }
    found
}

#[test]
fn any_order_of_writes_and_reverts_on_two_devices_leaves_what_the_rule_says() {
    let seeds = std::env::var("SEEDS").map_or(12, |seeds| seeds.parse().unwrap());
    let (mut checked, mut open_ones) = (0, 0);
    for seed in 0..seeds {
        let mut random = Random::of(seed);
        let kinds = [FieldKind::Select, FieldKind::Select, FieldKind::Checkbox];
        let mut b = board(*random.one(&kinds));
        let choices = b.options.len().max(2);
        let mut wrote: Vec<Wrote> = Vec::new();
        let mut orders: [Vec<usize>; 2] = Default::default();
        let (mut line, mut is_open) = (String::new(), false);
        for _ in 0..14 {
            let at = random.below(2);
            let seen: BTreeSet<usize> = orders[at].iter().copied().collect();
            let known = orders[at].clone();
            let mut step = Wrote {
                seen,
                ..Wrote::default()
            };
            let roll = random.below(10);
            let (act, on) = match roll {
                0..=1 => {
                    let reversed = random.below(2) == 1;
                    b.join(reversed);
                    let [ours, theirs] = &mut orders;
                    if reversed {
                        std::mem::swap(ours, theirs);
                    }
                    let mut all = ours.clone();
                    all.extend(theirs.iter().filter(|at| !ours.contains(at)));
                    orders = [all.clone(), all];
                    line += " |";
                    let rule = left_by(&wrote, &orders[0], true);
                    let is_apart = !b.agrees(0, &rule);
                    assert!(
                        !is_apart || wrote.iter().any(|one| one.reverted.is_some()),
                        "{seed}{line}"
                    );
                    is_open |= is_apart;
                    continue;
                }
                2..=5 => {
                    step.by_agent = random.below(2) == 1;
                    step.choice = Some(random.below(choices));
                    let act = if step.by_agent { 'a' } else { 'p' };
                    (act, step.choice.unwrap().to_string())
                }
                6 => ('p', String::new()),
                _ if known.is_empty() => continue,
                _ => {
                    let chosen: BTreeSet<usize> =
                        (0..=random.below(2)).map(|_| *random.one(&known)).collect();
                    let digit = |at: &usize| char::from_digit(*at as u32 + 1, 36).unwrap();
                    ('v', chosen.iter().rev().map(digit).collect())
                }
            };
            line += &format!(" {}{act}{on}", if at == 0 { 'x' } else { 'y' });
            let before = left_by(&wrote, &known, true);
            let was = (act == 'v').then(|| b.state(at));
            let done = b.act(at, act, &on);
            if act == 'v' {
                let newest = b.w[at].history(None, 1).unwrap().remove(0);
                step.reverted = Some(match newest.operation {
                    Operation::Revert { reverted, .. } if done.is_ok() => {
                        reverted.iter().map(|id| b.place(id)).collect()
                    }
                    _ => on.chars().map(|step| number(step) - 1).collect(),
                });
            }
            let Ok(action) = done else {
                line += "?";
                continue;
            };
            let named: Vec<usize> = b.went.iter().map(|id| b.place(id)).collect();
            orders[at].push(wrote.len());
            wrote.push(step);
            if let Some(was) = was {
                let [stood, stands] =
                    [&known, &orders[at]].map(|order| standing(&wrote, order, true));
                let mut taken = BTreeSet::from([wrote.len() - 1]);
                for of in (0..wrote.len()).rev() {
                    if taken.contains(&of) {
                        taken.extend(wrote[of].reverted.iter().flatten());
                    }
                }
                let first = known.iter().position(|at| taken.contains(at)).unwrap();
                let lost = known[first..].iter().filter(|at| !taken.contains(at));
                let lost = lost.filter(|at| stood.contains(at) && !stands.contains(at));
                let lost: Vec<usize> = lost.copied().collect();
                let context = format!("{seed}{line}: {:?}", b.kind);
                let now = b.cell(at, &b.row.clone());
                let told = |of: &usize| {
                    let choice = wrote[*of].choice;
                    let mut equal = stood.iter().filter(|held| wrote[**held].choice == choice);
                    let value = b.value(&choice.unwrap().to_string());
                    let is_hidden = b.kind != FieldKind::Select && value != now;
                    equal.any(|held| is_hidden || !stands.contains(held))
                };
                let mut reverts = wrote.iter().filter_map(|one| one.reverted.as_ref());
                let is_named = reverts.any(|chosen| chosen.len() > 1)
                    || lost.iter().all(|of| named.contains(of));
                let is_told = is_named && named.iter().all(told);
                assert!(is_open || is_told, "{context} {lost:?} {named:?}");
                let mut undone = b.copy(at);
                std::mem::swap(&mut b.w[at], &mut undone);
                b.w[at].undo(&owner()).unwrap().unwrap();
                assert_eq!(b.state(at), was, "{context}");
                b.w[at] = undone;
            }
            b.steps.push(action);
            assert!(b.shows_who_edited_last(at), "{seed}{line}");
            let rule = left_by(&wrote, &orders[at], true);
            checked += 1;
            if b.agrees(at, &rule) {
                continue;
            }
            let mut earlier = wrote[..wrote.len() - 1].iter();
            is_open |= line.contains('|')
                && earlier.any(|one| one.reverted.is_some())
                && b.agrees(at, &left_by(&wrote, &orders[at], false));
            assert!(
                is_open,
                "{seed}{line}: {rule:?} after {before:?}, {:?}",
                b.kind
            );
            open_ones += 1;
            let shown = b.cell(at, &b.row.clone());
            let persons = wrote
                .iter()
                .filter(|one| !one.by_agent)
                .filter_map(|one| one.choice);
            let persons: Vec<Cell> = persons.map(|at| b.value(&at.to_string())).collect();
            assert!(
                persons.contains(&shown) || !b.is_persons(at),
                "{seed}{line}"
            );
        }
    }
    assert!(checked > 10 * open_ones, "{checked} {open_ones}");
}

impl Board {
    fn digit(&self, id: &ActionId) -> char {
        char::from_digit(self.place(id) as u32 + 1, 36).unwrap()
    }

    fn place(&self, id: &ActionId) -> usize {
        self.steps.iter().position(|step| step == id).unwrap()
    }

    fn state(&mut self, at: usize) -> (Cell, String, bool) {
        let held = match self.kind {
            FieldKind::Select => self.held(at),
            _ => String::new(),
        };
        (self.cell(at, &self.row.clone()), held, self.is_persons(at))
    }

    fn agrees(&mut self, at: usize, rule: &BTreeMap<usize, bool>) -> bool {
        let shown = self.cell(at, &self.row.clone());
        let Some((choice, by_agent)) = rule.iter().next() else {
            return shown == Empty;
        };
        if self.kind == FieldKind::Select {
            let held: String = rule.keys().map(ToString::to_string).collect();
            return self.held(at) == held && self.is_persons(at) != *by_agent;
        }
        rule.len() > 1
            || shown == self.value(&choice.to_string()) && self.is_persons(at) != *by_agent
    }
}
