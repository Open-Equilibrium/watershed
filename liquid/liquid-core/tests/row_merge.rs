use crate::common;

use common::*;
use liquid_core::{
    Actor, Allows, AreaId, BlockId, Cell, Document, Error, FieldId, FieldKind, Mutation, OptionId,
    Permission, ProposalId, Row, RowId, Target, Template,
};
use serde_json::{Value, json};

struct Shop {
    w: Workspace,
    area: AreaId,
    agent: Actor,
    customers: BlockId,
    name: FieldId,
    phone: FieldId,
    rate: FieldId,
    paid: FieldId,
    tags: FieldId,
    options: [OptionId; 2],
    orders: BlockId,
    buyers: FieldId,
    sum: FieldId,
    kept: RowId,
    other: RowId,
    order: RowId,
    both: RowId,
}

fn text(text: &str) -> Cell {
    Cell::Text(text.into())
}

fn links<const N: usize>(rows: [&RowId; N]) -> Cell {
    Cell::Links(rows.map(Clone::clone).into())
}

fn shop() -> Shop {
    let (mut w, area, _) = private_page("Shop");
    let (customers, name) = titled_table(&mut w, &area, "Customers");
    let phone = field(&mut w, &customers, "Phone", FieldKind::Text);
    let rate = field(&mut w, &customers, "Rate", FieldKind::Number);
    let paid = field(&mut w, &customers, "Paid", FieldKind::Checkbox);
    let tags = field(&mut w, &customers, "Tags", FieldKind::Select);
    apply(&mut w, several_change(&customers, &tags, true)).unwrap();
    let options = ["New", "Export"].map(|name| option(&mut w, &customers, &tags, name));
    let orders = table_in_area(&mut w, &area, "Orders");
    let buyers = field(&mut w, &orders, "Buyers", FieldKind::Link);
    set_field_link(&mut w, &orders, &buyers, &customers);
    let sum = field(&mut w, &orders, "Sum", FieldKind::Formula);
    set_formula(
        &mut w,
        &orders,
        &sum,
        &format!("SUM({{{buyers}}}.{{{rate}}})"),
    );
    let kept = vec![
        (name.clone(), text("Acme")),
        (tags.clone(), Cell::Options(vec![options[0].clone()])),
    ];
    let kept = row_with(&mut w, &customers, kept);
    let other = vec![
        (name.clone(), text("Acme")),
        (phone.clone(), text("0301")),
        (rate.clone(), Cell::Number(20.0)),
        (tags.clone(), Cell::Options(options.to_vec())),
    ];
    let other = row_with(&mut w, &customers, other);
    let order = row_with(&mut w, &orders, vec![(buyers.clone(), links([&other]))]);
    let both = links([&other, &kept]);
    let both = row_with(&mut w, &orders, vec![(buyers.clone(), both)]);
    let agent = scribe(&mut w, Template::CanEdit);
    let mut shop = Shop {
        w,
        area,
        agent,
        customers,
        name,
        phone,
        rate,
        paid,
        tags,
        options,
        orders,
        buyers,
        sum,
        kept,
        other,
        order,
        both,
    };
    let edit = Allows {
        comment: true,
        ..EDIT
    };
    shop.reaches(vec![grant(Target::Workspace, edit)]);
    shop
}

impl Shop {
    fn reaches(&mut self, grants: Vec<liquid_core::Grant>) {
        let reach = role(&mut self.w, grants, Vec::new());
        allow_role(&mut self.w, reach);
    }

    fn merge(&mut self, prefer: &[&str]) -> Result<Value, String> {
        let rows = json!({
            "keep": self.kept.to_string(),
            "other": self.other.to_string(),
            "prefer": prefer,
        });
        let merged = self.w.cli(self.agent.clone(), "row merge", rows);
        merged.map(|it| it.0).map_err(|failure| failure.error)
    }

    fn refused(&mut self, why: &str) -> String {
        let before = (self.w.history(None, 500).unwrap().len(), self.shown());
        let refused = self.merge(&[]).unwrap_err();
        assert!(refused.contains(why), "{why}: {refused}");
        let after = (self.w.history(None, 500).unwrap().len(), self.shown());
        assert_eq!(before, after, "{why}");
        refused
    }

    fn shown(&mut self) -> [Vec<Row>; 2] {
        [&self.customers, &self.orders].map(|table| self.w.rows(table, &all()).unwrap().rows)
    }

    fn set(&mut self, row: &RowId, field: &FieldId, value: Cell) {
        set_cell(&mut self.w, &self.customers, row, field, value);
    }
}

fn cell(rows: &[Row], row: &RowId, field: &FieldId) -> Cell {
    let row = rows.iter().find(|known| known.id == *row).unwrap();
    row.cell(field).cloned().unwrap_or(Cell::Empty)
}

fn told_sum(order: &Row, field: &FieldId) -> Option<String> {
    let sum = order.computed.iter().find(|(known, _)| known == field);
    sum.map(|(_, sum)| sum.to_string())
}

#[test]
fn a_merge_fills_joins_and_moves_links_so_that_sums_stay_right_and_undoes_as_one() {
    let mut s = shop();
    let deputy = field(&mut s.w, &s.customers, "Deputy", FieldKind::Link);
    set_field_link(&mut s.w, &s.customers, &deputy, &s.customers);
    let (kept, other) = (s.kept.clone(), s.other.clone());
    s.set(&kept, &deputy, links([&other]));
    let papers = field(&mut s.w, &s.customers, "Papers", FieldKind::File);
    let [offer, deed] = ["offer.pdf", "deed.pdf"].map(|name| file(&mut s.w, name));
    s.set(&kept, &papers, Cell::Files(vec![offer.clone()]));
    s.set(
        &other,
        &papers,
        Cell::Files(vec![offer.clone(), deed.clone()]),
    );
    let before = s.shown();
    s.merge(&[]).unwrap();

    let [customers, orders] = s.shown();
    assert_eq!(customers.len(), 1);
    assert_eq!(cell(&customers, &kept, &s.phone), text("0301"));
    assert_eq!(cell(&customers, &kept, &s.rate), Cell::Number(20.0));
    let joined = Cell::Options(s.options.to_vec());
    assert_eq!(cell(&customers, &kept, &s.tags), joined);
    assert_eq!(cell(&customers, &kept, &deputy), Cell::Empty);
    let papers = cell(&customers, &kept, &papers);
    assert_eq!(papers, Cell::Files(vec![offer, deed]));
    for order in [&s.order, &s.both] {
        assert_eq!(cell(&orders, order, &s.buyers), links([&kept]));
        let order = orders.iter().find(|row| row.id == *order).unwrap();
        assert_eq!(told_sum(order, &s.sum), Some("20".into()));
    }
    let merged = entries(&mut s.w).remove(0);
    assert_eq!(
        merged.title,
        "Merged a row into “Acme” in “Customers”, changed 3 rows"
    );
    s.w.revert(&owner(), &merged.actions).unwrap();
    assert_eq!(s.shown(), before);
}

#[test]
fn values_that_differ_stop_a_merge_until_one_of_them_is_chosen() {
    let mut s = shop();
    let (kept, other) = (s.kept.clone(), s.other.clone());
    s.set(&kept, &s.phone.clone(), text("0402"));
    s.set(&other, &s.paid.clone(), Cell::Checkbox(true));
    let told = s.refused("--prefer");
    for part in ["Phone", "0402", "0301", "Paid", "false", "true"] {
        assert!(told.contains(part), "{part}: {told}");
    }
    assert!(!told.contains("Name") && !told.contains("Tags"), "{told}");
    s.merge(&["keep", "Paid=other"]).unwrap();
    let [customers, _] = s.shown();
    assert_eq!(cell(&customers, &kept, &s.phone), text("0402"));
    assert_eq!(cell(&customers, &kept, &s.paid), Cell::Checkbox(true));
    assert_eq!(cell(&customers, &kept, &s.name), text("Acme"));
}

#[test]
fn what_a_merge_would_lose_on_the_other_row_or_leave_without_it_stops_it() {
    let mut s = shop();
    let other = s.w.row_page(&s.customers, &s.other).unwrap();
    let home = page(&mut s.w, &s.area, "Visits");
    let mention = format!("[Acme](liquid://page/{other})");
    let comment = Mutation::AddComment {
        page: other.clone(),
        text: "Call first".into(),
        answers: None,
        id: None,
    };
    let comment = id_of!(Comment, created(&mut s.w, comment));
    s.refused("comment");
    let page = other.clone();
    apply(&mut s.w, Mutation::DeleteComment { page, comment }).unwrap();

    let (_, view) = section(&mut s.w, &other, None, "Likes tea");
    s.refused("Page with content");
    apply(&mut s.w, remove_view(&other, &view)).unwrap();

    let import = Mutation::ImportMarkdown {
        area: s.area.clone(),
        parent: Some(home.clone()),
        files: vec![liquid_core::MarkdownFile {
            path: "Trip.md".into(),
            text: mention,
        }],
        roots: Vec::new(),
        images: Vec::new(),
    };
    apply(&mut s.w, import).unwrap();
    s.refused("--linked-from");
    let both = [&s.customers, &s.orders].map(|it| grant(Target::Table(it.clone()), EDIT));
    s.reaches(both.clone().into());
    let hidden = s.refused("out of reach");
    delete_page(&mut s.w, &home);

    let [customers, orders] = both;
    s.reaches(vec![customers.clone()]);
    assert_eq!(s.refused("out of reach"), hidden);
    s.reaches(vec![customers.clone(), grant(orders.target.clone(), READ)]);
    assert_eq!(s.refused("out of reach"), hidden);

    let (secrets, _) = titled_table(&mut s.w, &s.area, "Secrets");
    let secret = row(&mut s.w, &secrets);
    let file = field(&mut s.w, &s.customers, "File", FieldKind::Link);
    set_field_link(&mut s.w, &s.customers, &file, &secrets);
    let at = s.other.clone();
    s.set(&at, &file, links([&secret]));
    s.reaches(vec![customers, orders]);
    assert_eq!(s.refused("out of reach"), hidden);
    s.set(&at, &file, Cell::Empty);
    s.merge(&[]).unwrap();
}

#[test]
fn a_merge_that_waited_is_refused_once_it_would_lose_what_was_added_since() {
    let mut s = shop();
    let suggest = |table: &BlockId| grant(Target::Table(table.clone()), SUGGEST);
    let on = vec![suggest(&s.customers), suggest(&s.orders)];
    s.reaches(on);
    let ask = |s: &mut Shop| {
        let asked = s.merge(&[]).unwrap();
        ProposalId::parse(asked["proposal"].as_str().unwrap()).unwrap()
    };
    let approve = |s: &mut Shop, proposal| {
        s.w.approve(&owner(), &Permission::Owner, &proposal)
            .map(|_| ())
    };
    let (kept, other) = (s.kept.clone(), s.other.clone());
    let waiting = ask(&mut s);
    s.set(&kept, &s.phone.clone(), text("0402"));
    let refused = approve(&mut s, waiting.clone());
    assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
    s.set(&kept, &s.phone.clone(), Cell::Empty);
    let late = vec![(s.buyers.clone(), links([&other]))];
    row_with(&mut s.w, &s.orders.clone(), late);
    assert!(matches!(approve(&mut s, waiting), Err(Error::Refused(_))));
    let waiting = ask(&mut s);
    approve(&mut s, waiting).unwrap();
    assert_eq!(s.shown()[0].len(), 1);
}

#[test]
fn two_devices_that_merge_two_rows_into_each_other_keep_one_with_all_values_and_one_undo_mends_the_links()
 {
    for ahead in [0, 1, 2, 9] {
        let s = shop();
        let (kept, other) = (s.kept.clone(), s.other.clone());
        let [mut a, mut b] = devices(s.w);
        for at in 0..ahead {
            let phone = text(&format!("0301-{at}"));
            set_cell(&mut b, &s.customers, &other, &s.phone, phone);
        }
        for (w, keep, other) in [(&mut a, &kept, &other), (&mut b, &other, &kept)] {
            let rows = json!({"keep": keep.to_string(), "other": other.to_string()});
            w.cli(s.agent.clone(), "row merge", rows).unwrap();
        }
        let merged = entries(&mut a).remove(0).actions;
        let docs = [&s.customers, &s.orders].map(|it| Document::Table(it.clone()));
        exchange(&mut a, &mut b, docs);
        let shown = [&mut a, &mut b].map(|w| w.rows(&s.customers, &all()).unwrap().rows);
        assert_eq!(shown[0], shown[1], "{ahead}");
        assert!(!shown[0].is_empty(), "{ahead}");
        for row in &shown[0] {
            assert_eq!(row.cell(&s.rate), Some(&Cell::Number(20.0)), "{ahead}");
            let tags = Cell::Options(s.options.to_vec());
            assert_eq!(row.cell(&s.tags), Some(&tags), "{ahead}");
        }
        a.revert(&owner(), &merged).unwrap();
        for order in a.rows(&s.orders, &all()).unwrap().rows {
            assert_eq!(told_sum(&order, &s.sum), Some("20".into()), "{ahead}");
        }
    }
}

#[test]
fn a_merged_row_stays_out_of_trash_and_undo_mends_what_came_back_from_there_meanwhile() {
    let mut s = shop();
    let returns = table_in_area(&mut s.w, &s.area, "Returns");
    let buyer = field(&mut s.w, &returns, "Buyer", FieldKind::Link);
    set_field_link(&mut s.w, &returns, &buyer, &s.customers);
    let link = vec![(buyer.clone(), links([&s.other]))];
    let back = row_with(&mut s.w, &returns, link);
    let deleted = delete_table(&mut s.w, &returns);
    let before = s.shown();
    s.merge(&[]).unwrap();
    let merged = entries(&mut s.w).remove(0).actions;
    let trash = s.w.trash().unwrap();
    assert_eq!(trash.len(), 1);
    assert_eq!((&trash[0].action, trash[0].below.len()), (&deleted, 0));

    s.w.restore_trash(&owner(), &deleted).unwrap();
    let rows = s.w.rows(&returns, &all()).unwrap().rows;
    assert_eq!(cell(&rows, &back, &buyer), Cell::Empty);
    let orders = delete_table(&mut s.w, &s.orders);
    s.w.revert(&owner(), &merged).unwrap();
    s.w.restore_trash(&owner(), &orders).unwrap();
    assert_eq!(s.shown(), before);
    let rows = s.w.rows(&returns, &all()).unwrap().rows;
    assert_eq!(cell(&rows, &back, &buyer), links([&s.other]));
}
