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

    fn ask(&mut self) -> ProposalId {
        let asked = self.merge(&[]).unwrap();
        ProposalId::parse(asked["proposal"].as_str().unwrap()).unwrap()
    }

    fn replaces(&mut self) -> FieldId {
        let link = field(&mut self.w, &self.customers, "Replaces", FieldKind::Link);
        set_field_link(&mut self.w, &self.customers, &link, &self.customers);
        link
    }

    fn customers_tab(&mut self) -> liquid_core::Tab {
        let (_, mut view) = self
            .w
            .table_view(&Permission::Owner, &self.customers)
            .unwrap();
        view.tabs.remove(0)
    }

    fn set_filters(&mut self, filters: Vec<liquid_core::Filter>) -> Mutation {
        Mutation::SetTab {
            tab: self.customers_tab().id,
            target: liquid_core::TabTarget::Table {
                block: self.customers.clone(),
            },
            change: tab_change(|it| it.filters = Some(filters)),
        }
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
    let approve = |s: &mut Shop, proposal| {
        s.w.approve(&owner(), &Permission::Owner, &proposal)
            .map(|_| ())
    };
    let (kept, other) = (s.kept.clone(), s.other.clone());
    let waiting = s.ask();
    s.set(&kept, &s.phone.clone(), text("0402"));
    let refused = approve(&mut s, waiting.clone());
    assert!(matches!(refused, Err(Error::Refused(_))), "{refused:?}");
    s.set(&kept, &s.phone.clone(), Cell::Empty);
    let late = vec![(s.buyers.clone(), links([&other]))];
    row_with(&mut s.w, &s.orders.clone(), late);
    assert!(matches!(approve(&mut s, waiting), Err(Error::Refused(_))));
    let waiting = s.ask();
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

#[test]
fn view_filters_and_groups_follow_the_merge_and_later_edits_survive_revert() {
    use liquid_core::{Layout, Match, TabSetup};
    let mut s = shop();
    let page = page(&mut s.w, &s.area, "Sales");
    let setup = TabSetup {
        filters: vec![filter(&s.buyers, Match::AnyOf(links([&s.other, &s.kept])))],
        group: Some(s.buyers.clone()),
        folded: vec![links([&s.other]), links([&s.kept])],
        ..TabSetup::of(Layout::Board)
    };
    let (_, view) = block(
        &mut s.w,
        Mutation::AddTableView {
            page: page.clone(),
            after: None,
            table: s.orders.clone(),
            title: String::new(),
            tabs: vec![setup],
        },
    );
    let tab = |w: &mut Workspace| w.view(&page, &view).unwrap().unwrap().tabs.remove(0);
    let before = tab(&mut s.w);
    s.reaches(
        [&s.orders, &s.customers]
            .map(|t| grant(Target::Table(t.clone()), EDIT))
            .into(),
    );
    assert!(!s.refused("out of reach").contains("Sales"));
    s.reaches(vec![grant(Target::Workspace, EDIT)]);
    s.merge(&[]).unwrap();
    let merged = entries(&mut s.w).remove(0).actions;
    let after = tab(&mut s.w).setup;
    assert_eq!(
        after.filters,
        vec![filter(&s.buyers, Match::AnyOf(links([&s.kept])))]
    );
    assert_eq!(after.folded, vec![links([&s.kept])]);
    apply(
        &mut s.w,
        Mutation::SetTab {
            target: (page.clone(), view.clone()).into(),
            tab: before.id,
            change: tab_change(|it| it.filters = Some(vec![])),
        },
    )
    .unwrap();
    s.w.revert(&owner(), &merged).unwrap();
    let restored = tab(&mut s.w).setup;
    assert!(restored.filters.is_empty());
    assert_eq!(restored.folded, before.setup.folded);
}

#[test]
fn a_chart_on_a_row_page_follows_the_merge_and_revert() {
    use liquid_core::{ChartSetup, ChartSource, Match};
    let mut s = shop();
    let page = s.w.row_page(&s.orders, &s.order).unwrap();
    let chart = chart_block(&mut s.w, &page);
    let setup = |row| ChartSetup {
        source: Some(ChartSource::Table(s.orders.clone())),
        filters: vec![filter(&s.buyers, Match::Is(links([row])))],
        ..Default::default()
    };
    let (before, after) = (setup(&s.other), setup(&s.kept));
    apply(&mut s.w, chart_change(&page, &chart, before.clone())).unwrap();
    s.merge(&[]).unwrap();
    let read = |w: &mut Workspace| w.chart(&page, &chart).unwrap().unwrap().setup;
    assert_eq!(read(&mut s.w), after);
    let merged = entries(&mut s.w).remove(0).actions;
    s.w.revert(&owner(), &merged).unwrap();
    assert_eq!(read(&mut s.w), before);
}

#[test]
fn changing_an_automation_needs_approval_and_never_runs_it() {
    use liquid_core::{CellChange, CellInput, ChangeRows, Match, Step, Trigger};
    let mut s = shop();
    let setup = |row| {
        let condition = filter(&s.buyers, Match::Is(links([row])));
        let add = Step::AddRow {
            table: s.orders.clone(),
            cells: vec![(s.buyers.clone(), CellInput::Value(links([row])))],
        };
        let trigger = Trigger::FieldChanged(s.orders.clone(), s.buyers.clone());
        let change = Step::ChangeRows(Box::new(ChangeRows {
            table: s.orders.clone(),
            filters: vec![condition.clone()],
            cells: vec![(
                s.buyers.clone(),
                CellChange::Set(CellInput::Value(links([row]))),
            )],
        }));
        let mut setup = rule("Repeat", trigger, vec![add, change]);
        setup.conditions.push(condition.clone());
        setup.steps[0].only_if.push(condition);
        setup
    };
    let (mut before, after) = (setup(&s.other), setup(&s.kept));
    automate(&mut s.w, before.clone());
    before.name = "Paused".into();
    let paused = automate(&mut s.w, before);
    apply(&mut s.w, role_change(&paused, Template::CanView.id())).unwrap();
    let off = Mutation::SetAutomationOn {
        automation: paused,
        on: false,
    };
    apply(&mut s.w, off).unwrap();
    let original = s.w.automations().unwrap();
    let id = s.ask();
    let told = s.w.proposals().unwrap().remove(0).description;
    let (active, paused) = told.split_once("“Paused”").unwrap();
    assert!(
        active.contains("Repeat") && active.contains("runs from now on"),
        "{told}"
    );
    assert!(paused.contains("stays off"), "{told}");
    let merged = s.w.approve(&owner(), &Permission::Owner, &id).unwrap();
    assert_eq!(s.shown()[1].len(), 2);
    let mut expected = original.clone();
    for rule in &mut expected {
        rule.setup.conditions.clone_from(&after.conditions);
        rule.setup.steps.clone_from(&after.steps);
    }
    assert_eq!(s.w.automations().unwrap(), expected);
    s.w.revert(&owner(), &[merged.action]).unwrap();
    assert_eq!(s.w.automations().unwrap(), original);
}

#[test]
fn only_a_person_merging_directly_keeps_an_active_schedule_on_this_device() {
    use liquid_core::{Match, Trigger};
    for approved in [true, false] {
        let mut s = shop();
        let date = field(&mut s.w, &s.orders, "Due", FieldKind::Date);
        let trigger = Trigger::DateComes(s.orders.clone(), date, 540);
        let mut setup = rule("Reminder", trigger, vec![notify("Due")]);
        setup
            .conditions
            .push(filter(&s.buyers, Match::Is(links([&s.other]))));
        let id = automate(&mut s.w, setup);
        apply(&mut s.w, switch_on(&id)).unwrap();
        let waiting = s.ask();
        let mut proposal = s.w.proposals().unwrap().remove(0);
        let merged = if approved {
            let told = proposal.description;
            assert!(
                told.contains("Reminder") && told.contains("stays off"),
                "{told}"
            );
            let merged = s.w.approve(&owner(), &Permission::Owner, &waiting).unwrap();
            assert!(merged.left.notices[0].contains("“Reminder” stays off"));
            merged
        } else {
            apply(&mut s.w, proposal.steps.remove(0).mutation).unwrap()
        };
        assert!(merged.ran.is_empty());
        assert_eq!(s.shown()[0].len(), 1);
        assert_eq!(s.w.automations().unwrap()[0].on, !approved);
    }
}

#[test]
fn approval_rechecks_table_filters_and_undo_respects_later_changes() {
    use liquid_core::Match;
    let mut s = shop();
    let link = s.replaces();
    s.reaches(vec![grant(Target::Workspace, SUGGEST)]);
    let stale = s.ask();
    let before = vec![filter(&link, Match::AnyOf(links([&s.other])))];
    let set = s.set_filters(before.clone());
    apply(&mut s.w, set).unwrap();
    assert!(matches!(
        s.w.approve(&owner(), &Permission::Owner, &stale),
        Err(Error::Refused(_))
    ));
    let fresh = s.ask();
    s.w.approve(&owner(), &Permission::Owner, &fresh).unwrap();
    assert_eq!(
        s.customers_tab().setup.filters,
        vec![filter(&link, Match::AnyOf(links([&s.kept])))]
    );
    s.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(s.customers_tab().setup.filters, before);
    s.w.redo(&owner()).unwrap().unwrap();
    let clear = s.set_filters(vec![]);
    apply_as(&mut s.w, &owner(), clear).unwrap();
    s.w.undo(&owner()).unwrap().unwrap();
    assert!(s.customers_tab().setup.filters.is_empty());
    assert_eq!(s.shown()[0].len(), 2);
}

#[test]
fn a_filter_into_a_previous_table_stops_a_merge_like_a_cell_there() {
    use liquid_core::Match;
    let mut s = shop();
    let former = table_in_area(&mut s.w, &s.area, "Former");
    let other = row(&mut s.w, &former);
    let buyer = field(&mut s.w, &s.customers, "Former buyer", FieldKind::Link);
    set_field_link(&mut s.w, &s.customers, &buyer, &former);
    let filters = vec![filter(&buyer, Match::Is(links([&other])))];
    let set = s.set_filters(filters);
    apply(&mut s.w, set).unwrap();
    let moving = moved_rows(&former, vec![other], &s.customers);
    s.other = id_of!(Rows, created(&mut s.w, moving)).remove(0);
    s.refused("out of reach");
}

#[test]
fn the_merge_itself_never_triggers_a_rule_on_relinked_cells() {
    let mut s = shop();
    let trigger = liquid_core::Trigger::FieldChanged(s.orders.clone(), s.buyers.clone());
    automate(&mut s.w, rule("Watch", trigger, vec![notify("Changed")]));
    s.reaches(vec![grant(Target::Workspace, SUGGEST)]);
    s.merge(&[]).unwrap();
    let mut proposal = s.w.proposals().unwrap().remove(0);
    let merge = proposal.steps.remove(0).mutation;
    let id = proposal.id;
    let protected = Mutation::ProtectTable {
        table: s.orders.clone(),
        roles: vec![],
    };
    let protection = apply(&mut s.w, protected).unwrap().action;
    assert!(matches!(
        s.w.approve(&owner(), &Permission::Owner, &id),
        Err(Error::Refused(_))
    ));
    s.w.revert(&owner(), &[protection]).unwrap();
    assert!(apply(&mut s.w, merge).unwrap().ran.is_empty());
}

#[test]
fn filters_that_become_identical_collapse_in_place() {
    use liquid_core::Match;
    let mut s = shop();
    let link = s.replaces();
    let ask = |id: &RowId| filter(&link, Match::NoneOf(links([id])));
    let unrelated = filter(&s.phone, Match::Empty);
    let before = vec![
        ask(&s.other),
        unrelated.clone(),
        ask(&s.kept),
        unrelated.clone(),
    ];
    let set = s.set_filters(before.clone());
    apply(&mut s.w, set).unwrap();
    s.merge(&[]).unwrap();
    let after = s.customers_tab().setup.filters;
    let merged = entries(&mut s.w).remove(0).actions;
    s.w.revert(&owner(), &merged).unwrap();
    assert_eq!(s.customers_tab().setup.filters, before);
    assert_eq!(after, [ask(&s.kept), unrelated.clone(), unrelated]);
}

#[test]
fn revert_restores_the_old_group_limit_and_keeps_a_newer_one_on_both_tabs() {
    use liquid_core::{GroupLimit, TabTarget};
    let mut s = shop();
    let link = s.replaces();
    let page = page(&mut s.w, &s.area, "Sales");
    let (_, view) = block(&mut s.w, show_table(&page, &s.customers));
    let table = TabTarget::Table {
        block: s.customers.clone(),
    };
    let shown = TabTarget::from((page.clone(), view.clone()));
    let tabs = |s: &mut Shop| {
        let tab = s.w.view(&page, &view).unwrap().unwrap().tabs.remove(0);
        [(table.clone(), s.customers_tab()), (shown.clone(), tab)]
    };
    let limit = |id: &RowId, rows| GroupLimit {
        field: link.clone(),
        value: links([id]),
        rows,
    };
    let set = |s: &mut Shop, limit: GroupLimit| {
        for (target, tab) in tabs(s) {
            let change = tab_change(|it| {
                it.group = Some(Some(link.clone()));
                it.limits.set.push(limit.clone());
            });
            let tab = tab.id;
            apply(
                &mut s.w,
                Mutation::SetTab {
                    target,
                    tab,
                    change,
                },
            )
            .unwrap();
        }
    };
    let old = limit(&s.other, 5);
    let newer = limit(&s.kept, 9);
    set(&mut s, old.clone());
    s.merge(&[]).unwrap();
    let merged = entries(&mut s.w).remove(0).actions;
    for (_, tab) in tabs(&mut s) {
        assert_eq!(tab.setup.limits, [limit(&s.kept, 5)]);
    }
    set(&mut s, newer.clone());
    s.w.revert(&owner(), &merged).unwrap();
    for (_, tab) in tabs(&mut s) {
        let limits = tab.setup.limits;
        assert!(limits.contains(&old) && limits.contains(&newer));
    }
}

#[test]
fn a_filter_on_a_removed_field_is_left_alone() {
    let mut s = shop();
    let field = s.replaces();
    let inactive = filter(&field, liquid_core::Match::Is(links([&s.other])));
    let set = s.set_filters(vec![inactive.clone()]);
    apply(&mut s.w, set).unwrap();
    let remove = Mutation::RemoveField {
        block: s.customers.clone(),
        field,
    };
    apply(&mut s.w, remove).unwrap();
    s.merge(&[]).unwrap();
    assert_eq!(s.shown()[0].len(), 1);
    assert_eq!(s.customers_tab().setup.filters, [inactive]);
}

#[test]
fn reverting_chained_merges_in_either_order_restores_values_and_links_once() {
    for (earlier_first, redone) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut s = shop();
        let last = row(&mut s.w, &s.customers);
        let field = s.replaces();
        let original = filter(&field, liquid_core::Match::Is(links([&s.other])));
        let mut set = s.set_filters(vec![original]);
        if let Mutation::SetTab { change, .. } = &mut set {
            change.group = Some(Some(field));
            change.folded.set.push(links([&s.other]));
        }
        apply(&mut s.w, set).unwrap();
        let settings = s.customers_tab().setup;
        let before = s.shown();
        s.merge(&[]).unwrap();
        let first = entries(&mut s.w).remove(0).actions;
        s.other = s.kept;
        s.kept = last;
        let second = if redone {
            let middle = s.shown();
            s.reaches(vec![grant(Target::Workspace, SUGGEST)]);
            let id = s.ask();
            let second = s.w.approve(&owner(), &Permission::Owner, &id).unwrap();
            let merged = s.shown();
            s.w.undo(&owner()).unwrap().unwrap();
            assert_eq!(s.shown(), middle);
            s.w.redo(&owner()).unwrap().unwrap();
            assert_eq!(s.shown(), merged);
            vec![second.action]
        } else {
            s.merge(&[]).unwrap();
            entries(&mut s.w).remove(0).actions
        };
        let mut steps = [first, second];
        if !earlier_first {
            steps.reverse();
        }
        for step in steps {
            s.w.revert(&owner(), &step).unwrap();
        }
        assert_eq!(s.shown(), before);
        assert_eq!(
            s.customers_tab().setup,
            settings,
            "{earlier_first} {redone}"
        );
    }
}

#[test]
fn restoring_a_filter_on_a_missing_row_never_widens_the_view() {
    use liquid_core::{Layout, Match, TabSetup};
    let mut s = shop();
    let unrelated = row(&mut s.w, &s.customers);
    row_with(
        &mut s.w,
        &s.orders,
        vec![(s.buyers.clone(), links([&unrelated]))],
    );
    let sales = page(&mut s.w, &s.area, "Sales");
    let (_, view) = block(
        &mut s.w,
        Mutation::AddTableView {
            page: sales.clone(),
            after: None,
            table: s.orders.clone(),
            title: String::new(),
            tabs: vec![TabSetup {
                filters: vec![filter(&s.buyers, Match::Is(links([&s.other])))],
                ..TabSetup::of(Layout::Table)
            }],
        },
    );
    let old = versions(&mut s.w, &sales).remove(0);
    section(&mut s.w, &sales, None, "Later");
    s.merge(&[]).unwrap();
    s.reaches(vec![grant(Target::Workspace, READ)]);
    let count = |s: &mut Shop| {
        let tab = s.w.view(&sales, &view).unwrap().unwrap().tabs.remove(0);
        let args = json!({"view": view.to_string(), "tab": tab.id.to_string()});
        s.w.cli(s.agent.clone(), "view rows", args).unwrap().0["count"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(count(&mut s), 2);
    s.w.restore(&owner(), &sales, &old).unwrap();
    assert_eq!(count(&mut s), 0);
}

#[test]
fn reverting_a_redirect_removes_the_inherited_link_from_a_later_merged_row() {
    let mut s = shop();
    let (a, b) = (s.other.clone(), s.kept.clone());
    let [c, d] = [(); 2].map(|_| row(&mut s.w, &s.customers));
    let link = s.replaces();
    s.set(&a, &link, links([&c]));
    let before = s.shown();
    let steps = [(a, b.clone()), (c, d.clone()), (b, d)].map(|(from, to)| {
        s.other = from;
        s.kept = to;
        s.merge(&[]).unwrap();
        entries(&mut s.w).remove(0).actions
    });
    for step in steps {
        s.w.revert(&owner(), &step).unwrap();
    }
    assert_eq!(s.shown(), before);
}

#[test]
fn a_waiting_merge_cannot_discard_a_new_value_on_either_row() {
    for prefer in ["Phone=other", "Phone=keep"] {
        let mut s = shop();
        s.reaches(vec![grant(Target::Workspace, SUGGEST)]);
        s.set(&s.kept.clone(), &s.phone.clone(), text("0201"));
        let asked = s.merge(&[prefer]).unwrap();
        let id = ProposalId::parse(asked["proposal"].as_str().unwrap()).unwrap();
        let row = if prefer == "Phone=other" {
            &s.kept
        } else {
            &s.other
        };
        s.set(&row.clone(), &s.phone.clone(), text("0402"));
        let before = s.shown();
        let allowed = s.w.approve(&owner(), &Permission::Owner, &id);
        assert!(matches!(allowed, Err(Error::Refused(_))));
        assert_eq!(s.shown(), before);
    }
}
