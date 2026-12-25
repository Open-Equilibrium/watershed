#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, Allows, BlockId, Cell, FieldId, FieldKind, Grant, Mutation, PageId, Purge, RoleId,
    RowId, SectionEdit, Sensitive, Target, Template, TextMark, ViewId,
};
use serde_json::{Value, json};

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = (self.0)
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) as usize % sides
    }
}

enum Hidden {
    Page(PageId),
    Row(BlockId, RowId),
}

struct Desk {
    w: Workspace,
    agent: Actor,
    role: RoleId,
    page: PageId,
    table: BlockId,
    row: RowId,
    to_pay: FieldId,
    pay: (BlockId, FieldId),
    hidden: Vec<(PageId, Hidden)>,
    lines: Vec<(BlockId, String)>,
}

impl Desk {
    fn new(dice: &mut Dice) -> Self {
        let (mut w, area_here, _) = private_page("Secret start");
        let there = area(&mut w, "Secret Area");
        let table = table_in_area(&mut w, &area_here, "Tasks");
        let title = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let row_here = row(&mut w, &table);
        set_cell(
            &mut w,
            &table,
            &row_here,
            &title,
            Cell::Text("Order".into()),
        );
        let page_here = w.row_page(&table, &row_here).unwrap();
        let pay = table_in_area(&mut w, &area_here, "Secret pay");
        let name = w.database(&pay).unwrap().unwrap().fields[0].id.clone();
        let amount = field(&mut w, &pay, "Secret amount", FieldKind::Number);
        let to_pay = field(&mut w, &table, "To pay", FieldKind::Link);
        let link = Mutation::SetFieldLink {
            block: table.clone(),
            field: to_pay.clone(),
            table: Some(pay.clone()),
        };
        apply(&mut w, link).unwrap();
        let mut hidden = Vec::new();
        for at in 0..2 + dice.roll(4) {
            let title = format!("Secret {at}");
            if dice.roll(3) == 0 {
                let paid = row(&mut w, &pay);
                set_cell(&mut w, &pay, &paid, &name, Cell::Text(title));
                set_cell(&mut w, &pay, &paid, &amount, Cell::Number(4711.));
                let page = w.row_page(&pay, &paid).unwrap();
                hidden.push((page, Hidden::Row(pay.clone(), paid)));
            } else {
                let area = [&area_here, &there][dice.roll(2)];
                let page = page(&mut w, area, &title);
                hidden.push((page.clone(), Hidden::Page(page)));
            }
        }
        let agent = scribe(&mut w, Template::CanEdit);
        let grant = Grant {
            target: Target::Table(table.clone()),
            allows: Allows {
                read: true,
                apply: true,
                ..Allows::default()
            },
        };
        let narrow = role(&mut w, vec![grant], Sensitive::ALL.into());
        allow_role(&mut w, narrow.clone());
        Self {
            w,
            agent,
            role: narrow,
            page: page_here,
            table,
            row: row_here,
            to_pay,
            pay: (pay, amount),
            hidden,
            lines: Vec::new(),
        }
    }

    fn fill(&mut self, dice: &mut Dice) {
        let mut after: Option<ViewId> = None;
        for at in 0..3 + dice.roll(5) {
            let label = format!("Line {at}");
            let (block, view) = section(&mut self.w, &self.page, after.as_ref(), &label);
            let edit = match dice.roll(4) {
                0 => {
                    let (table, amount) = &self.pay;
                    let formula = format!("SUM({{{table}.{amount}}}) + 0.5");
                    SectionEdit::Value { at: 1, formula }
                }
                _ => {
                    let (target, _) = &self.hidden[dice.roll(self.hidden.len())];
                    let mut url = format!("liquid://page/{target}");
                    if dice.roll(3) == 0 {
                        url = format!("{url}/{block}");
                    }
                    self.lines.push((block.clone(), url.clone()));
                    let mark = TextMark::Link(url);
                    let (start, end) = (1, 1 + label.len());
                    SectionEdit::Mark { start, end, mark }
                }
            };
            let edit = Mutation::EditSection {
                page: self.page.clone(),
                block,
                edits: vec![edit],
            };
            apply(&mut self.w, edit).unwrap();
            after = Some(view);
        }
        let (_, view) = section(&mut self.w, &self.page, after.as_ref(), "Last words.");
        let after = Some(view);
        let rows = self.hidden.iter().filter_map(|(_, hidden)| match hidden {
            Hidden::Row(_, row) => Some(row.clone()),
            Hidden::Page(_) => None,
        });
        let (table, row, field) = (&self.table, &self.row, &self.to_pay);
        let rows: Vec<RowId> = rows.collect();
        if !rows.is_empty() {
            set_cell(&mut self.w, table, row, field, Cell::Links(rows));
        }
        if dice.roll(2) == 0 {
            let shows = Mutation::AddTableView {
                page: self.page.clone(),
                after,
                table: self.pay.0.clone(),
                title: String::new(),
                tabs: Vec::new(),
            };
            apply(&mut self.w, shows).unwrap();
        }
    }

    fn asks(&mut self, command: &str, asked: Value) -> Result<Value, String> {
        let done = self.w.cli(self.agent.clone(), command, asked);
        done.map(|(done, _)| done)
            .map_err(|failure| format!("{} {}", failure.code, failure.error))
    }

    fn read(&mut self) -> Value {
        let page = self.page.to_string();
        self.asks("page read", json!({ "page": page })).unwrap()
    }

    fn edit(&mut self, old: &str, new: &str) -> Result<Value, String> {
        let version = self.read()["version"].clone();
        let text = json!([{"old": old, "new": new}]).to_string();
        let page = self.page.to_string();
        let asked = json!({"page": page, "version": version, "text": text});
        self.asks("page edit", asked)
    }

    fn links(&mut self) -> Vec<String> {
        let mut links = Vec::new();
        for (block, _) in self.lines.clone() {
            for paragraph in self.w.section(&self.page, &block).unwrap().unwrap() {
                let marks = paragraph.runs.into_iter().flat_map(|run| run.marks);
                links.extend(marks.filter_map(|mark| match mark {
                    TextMark::Link(url) => Some(url),
                    _ => None,
                }));
            }
        }
        links
    }

    fn remove_hidden(&mut self) {
        for (_, hidden) in &self.hidden {
            let gone = match hidden {
                Hidden::Page(page) => Mutation::DeletePage { page: page.clone() },
                Hidden::Row(block, row) => Mutation::RemoveRow {
                    block: block.clone(),
                    row: row.clone(),
                },
            };
            apply(&mut self.w, gone).unwrap();
        }
    }
}

#[test]
fn page_read_names_nothing_the_role_cannot_read_and_tells_hidden_from_deleted_in_no_way() {
    let (mut links, mut values) = (0, 0);
    for seed in 0..60 {
        let dice = &mut Dice(seed);
        let mut desk = Desk::new(dice);
        desk.fill(dice);
        let read = desk.read();
        let shown = read.to_string();
        assert!(!shown.contains("Secret"), "seed {seed}: {shown}");
        let mut signs = shown.split(|sign: char| !sign.is_alphanumeric());
        let is_paid = |signs: &str| ["4711", "711"].contains(&signs);
        assert!(!signs.any(is_paid), "seed {seed}: {shown}");
        let hidden = shown.matches("[hidden](liquid://value/").count();
        let of_values = shown.matches("](liquid://value/").count();
        assert_eq!(of_values, hidden, "seed {seed}: {shown}");
        values += hidden;
        let wanted: Vec<String> = desk.lines.iter().map(|(_, url)| url.clone()).collect();
        links += wanted.len();
        let markdown = read["markdown"].as_str().unwrap().to_owned();
        for url in &wanted {
            assert!(markdown.contains(&format!("]({url})")), "seed {seed}");
        }
        assert_eq!(desk.links(), wanted, "seed {seed}");
        if let Some(line) = markdown.lines().find(|line| line.contains("page/")) {
            let edited = line.replace("Line", "This line");
            desk.edit(line, &edited).unwrap();
            assert_eq!(desk.links(), wanted, "seed {seed}");
        }
        let target = desk.hidden[0].0.to_string();
        let nowhere = "0123456789abcdef0123456789abcdef";
        let answers = |desk: &mut Desk| {
            [("Last", &*target), ("words", nowhere)].map(|(word, to)| {
                let said = desk.edit(word, &format!("[{word}](liquid://page/{to})"));
                said.map(|_| ()).map_err(|said| said.replace(to, "it"))
            })
        };
        let [known, unknown] = answers(&mut desk);
        assert_eq!(known, Ok(()), "seed {seed}");
        assert_eq!(known, unknown, "seed {seed}");
        let before = desk.read();
        desk.remove_hidden();
        let after = desk.read();
        assert_eq!(before["markdown"], after["markdown"], "seed {seed}");
        assert_eq!(before["left_out"], after["left_out"], "seed {seed}");
        let pay = desk.pay.0.clone();
        apply(&mut desk.w, Mutation::DeleteTable { block: pay.clone() }).unwrap();
        let gone = desk.read();
        assert_eq!(before["markdown"], gone["markdown"], "seed {seed}");
        allow_role(&mut desk.w, Template::CanEdit.id());
        if hidden > 0 {
            let seen = desk.read()["markdown"].to_string();
            let refs = seen.matches("[#REF!](liquid://value/").count();
            assert_eq!(refs, hidden, "seed {seed}: {seen}");
        }
        desk.w.purge(&owner(), &Purge::Table(pay)).unwrap();
        allow_role(&mut desk.w, desk.role.clone());
        let seen = desk.read()["markdown"].to_string();
        assert!(!seen.contains("REF"), "seed {seed}: {seen}");
    }
    assert!(links > 100 && values > 30, "{links} {values}");
}
