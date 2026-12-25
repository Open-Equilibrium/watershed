#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Applied, AreaId, Attention, AutomationId, AutomationSetup, BlockId, Capability,
    Cell::{self, *},
    CellInput, Changed, Created, Error, FieldId, FieldKind as Kind, Filter, Found, Grant,
    MAX_AUTOMATION_TEXT, MAX_CONDITIONS,
    Match::*,
    MovingDate,
    Mutation::{self, *},
    Operation, OptionId, Permission, Place, Regroup, RoleLack, RowId, SectionEdit, Sensitive,
    Step::{self, Notify, Set},
    Target, Template,
    Trigger::{self, *},
    Value,
};
use serde_json::json;

fn notify(message: &str) -> Step {
    Notify {
        message: message.into(),
    }
}
fn filter(field: &FieldId, matches: liquid_core::Match) -> Filter {
    Filter {
        field: field.clone(),
        matches,
    }
}
fn rule(trigger: Trigger, conditions: Vec<Filter>, steps: Vec<Step>) -> AutomationSetup {
    AutomationSetup {
        name: "Budget".into(),
        trigger: Some(trigger),
        conditions,
        steps: steps.into_iter().map(Into::into).collect(),
        outside: false,
    }
}
fn create(w: &mut Workspace, setup: AutomationSetup) -> Result<AutomationId, Error> {
    let Some(Created::Automation(id)) = apply(
        w,
        CreateAutomation {
            setup: Box::new(setup),
        },
    )?
    .created
    else {
        panic!()
    };
    Ok(id)
}
fn sheet(w: &mut Workspace, area: &AreaId, name: &str) -> (BlockId, FieldId) {
    let t = table_in_area(w, area, name);
    let name = w.database(&t).unwrap().unwrap().fields[0].id.clone();
    (t, name)
}
struct Budget {
    w: Workspace,
    private: AreaId,
    t: BlockId,
    name: FieldId,
    amount: FieldId,
    category: FieldId,
    review: OptionId,
}
impl Budget {
    fn new() -> Self {
        let mut w = workspace();
        let private = area(&mut w, "Private");
        let (t, name) = sheet(&mut w, &private, "Expenses");
        let amount = field(&mut w, &t, "Amount", Kind::Number);
        let category = field(&mut w, &t, "Category", Kind::Select);
        let review = option(&mut w, &t, &category, "Review");
        Self {
            w,
            private,
            t,
            name,
            amount,
            category,
            review,
        }
    }
    fn changed(&self, field: &FieldId) -> Trigger {
        FieldChanged(self.t.clone(), field.clone())
    }
    fn flag(&self) -> AutomationSetup {
        rule(
            self.changed(&self.amount),
            vec![filter(&self.amount, Above(Number(500.)))],
            vec![
                Set {
                    field: self.category.clone(),
                    value: Select(self.review.clone()),
                },
                notify(&format!("{{{}}} spent", self.amount)),
            ],
        )
    }
    fn edit(&mut self, m: Mutation) -> Applied {
        apply(&mut self.w, m).unwrap()
    }
    fn row(&mut self) -> RowId {
        row(&mut self.w, &self.t)
    }
    fn set(&mut self, row: &RowId, field: &FieldId, value: Cell) -> Applied {
        self.edit(SetCell {
            block: self.t.clone(),
            row: row.clone(),
            field: field.clone(),
            value,
        })
    }
}

#[test]
fn moving_into_a_group_fires_change_and_test_uses_only_the_last_row() {
    let mut b = Budget::new();
    let setup = b.flag();
    let id = create(&mut b.w, setup).unwrap();
    assert_eq!(b.w.test(&owner(), &id).unwrap_err(), Error::NotFound);
    let first = b.row();
    let last = b.row();
    let amount = b.amount.clone();
    for r in [&first, &last] {
        assert!(b.set(r, &amount, Number(10.)).ran.is_empty());
    }
    assert!(b.w.test(&owner(), &id).unwrap().outcome.is_ok());
    let rows = b.w.rows(&b.t, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&b.category), None);
    assert_eq!(rows[1].cell(&b.category), Some(&Select(b.review.clone())));
    let trigger = b.changed(&b.category);
    create(&mut b.w, rule(trigger, vec![], vec![notify("Changed")])).unwrap();
    let drop = |place, group, sub| MoveRow {
        block: b.t.clone(),
        row: first.clone(),
        place,
        group,
        from: None,
        sub,
    };
    let across = drop(
        Place::Last,
        None,
        Some(Box::new(Regroup {
            field: b.category.clone(),
            value: Select(b.review.clone()),
            from: None,
        })),
    );
    let back = drop(Place::First, Some((b.category.clone(), Cell::Empty)), None);
    let down = drop(
        Place::After(last),
        Some((b.category.clone(), Select(b.review.clone()))),
        None,
    );
    for change in [across, back, down] {
        let moved = b.edit(change);
        assert_eq!(moved.ran.len(), 1);
        assert_eq!(moved.ran[0].notices, ["Changed"]);
    }
    assert_eq!(
        b.w.rows(&b.t, &all()).unwrap().rows[1].cell(&b.category),
        Some(&Select(b.review))
    );
}

#[test]
fn invalid_triggers_conditions_and_values_are_refused() {
    let mut b = Budget::new();
    let f = field(&mut b.w, &b.t, "Double", Kind::Formula);
    let date = field(&mut b.w, &b.t, "Due", Kind::Date);
    let base = b.flag();
    create(
        &mut b.w,
        AutomationSetup {
            trigger: None,
            conditions: vec![],
            steps: vec![],
            ..base.clone()
        },
    )
    .unwrap();
    let button = field(&mut b.w, &b.t, "Post", Kind::Button);
    let mut reject = |setup, error| assert_eq!(create(&mut b.w, setup), Err(error));
    reject(
        AutomationSetup {
            steps: vec![notify(&format!("Clicked {{{button}}}")).into()],
            ..base.clone()
        },
        Error::NotFound,
    );
    for trigger in [
        Clicked(b.t.clone(), b.amount.clone()),
        FieldChanged(b.t.clone(), f.clone()),
    ] {
        reject(
            AutomationSetup {
                trigger: Some(trigger),
                ..base.clone()
            },
            Error::WrongKind,
        );
    }
    for (field, value, error) in [
        (f.clone(), Number(1.), Error::WrongKind),
        (b.amount.clone(), Text("many".into()), Error::WrongKind),
        (
            b.name,
            Text("x".repeat(MAX_AUTOMATION_TEXT + 1)),
            Error::TooLong,
        ),
    ] {
        reject(
            AutomationSetup {
                steps: vec![Set { field, value }.into()],
                ..base.clone()
            },
            error,
        );
    }
    for condition in [
        filter(&f, Is(Number(f64::NAN))),
        filter(&f, IsNot(Number(f64::INFINITY))),
        filter(&f, Above(Number(f64::NEG_INFINITY))),
        filter(&f, Below(Number(f64::NAN))),
        filter(&b.amount, Above(Text("x".into()))),
        filter(&date, Between("2026-01-01".into(), "soon".into())),
        filter(&f, Between("2026-01-01".into(), "2026-12-31".into())),
        filter(&f, Moving(MovingDate::Today)),
    ] {
        reject(
            AutomationSetup {
                conditions: vec![condition],
                ..base.clone()
            },
            Error::WrongKind,
        );
    }
    reject(
        AutomationSetup {
            conditions: vec![base.conditions[0].clone(); MAX_CONDITIONS + 1],
            ..base.clone()
        },
        Error::TooMany,
    );
    reject(
        AutomationSetup {
            trigger: None,
            ..base
        },
        Error::NotFound,
    );
}

#[test]
fn removed_fields_and_options_disable_only_dependent_steps_and_allow_repair() {
    let mut b = Budget::new();
    let setup = b.flag();
    let id = create(&mut b.w, setup).unwrap();
    let trigger = b.changed(&b.amount);
    let select = Select(b.review.clone());
    create(
        &mut b.w,
        rule(
            trigger,
            vec![filter(&b.category, Is(select.clone()))],
            vec![notify("Reviewed")],
        ),
    )
    .unwrap();
    let r = b.row();
    let category = b.category.clone();
    b.set(&r, &category, select);
    let remove = |field, option| RemoveOption {
        block: b.t.clone(),
        field,
        option,
    };
    assert_eq!(
        apply(&mut b.w, remove(b.amount.clone(), b.review.clone())),
        Err(Error::WrongKind)
    );
    let missing = OptionId::parse(&"0".repeat(32)).unwrap();
    assert_eq!(
        apply(&mut b.w, remove(category.clone(), missing)),
        Err(Error::NotFound)
    );
    apply(&mut b.w, remove(category.clone(), b.review.clone())).unwrap();
    assert!(
        b.w.rows(&b.t, &all()).unwrap().rows[0]
            .cell(&category)
            .is_none()
    );
    let rules = b.w.automations().unwrap();
    assert_eq!(rules.len(), 2);
    assert!(rules.iter().all(|a| !a.on
        && matches!(&a.attention,Some(Attention::OptionRemoved{option,..}) if option=="Review")));
    assert!(
        rules
            .iter()
            .find(|a| a.id != id)
            .unwrap()
            .setup
            .conditions
            .is_empty()
    );
    let on = SetAutomationOn {
        automation: id.clone(),
        on: true,
    };
    b.edit(on.clone());
    b.edit(RemoveField {
        block: b.t.clone(),
        field: b.amount.clone(),
    });
    let mut broken =
        b.w.automations()
            .unwrap()
            .into_iter()
            .find(|a| a.id == id)
            .unwrap();
    assert!(!broken.on && broken.setup.conditions.is_empty());
    assert_eq!(broken.setup.steps, [notify("{Amount} spent").into()]);
    assert_eq!(apply(&mut b.w, on.clone()), Err(Error::NotAllowed));
    broken.setup.trigger = Some(b.changed(&b.name));
    b.edit(SetAutomation {
        automation: id,
        setup: Box::new(broken.setup),
    });
    b.edit(on);
    assert!(b.w.automations().unwrap().iter().any(|a| a.on));
}

#[test]
fn conditions_and_notices_use_shown_values_and_keep_last_nonblank_results() {
    let mut b = Budget::new();
    let amount = b.amount.clone();
    let date = field(&mut b.w, &b.t, "Due", Kind::Date);
    let [double, label, large] = [
        ("Double", format!("{{{amount}}} * 2")),
        ("Label", format!("IF({{{amount}}} > 100, \"big\", \"\")")),
        ("Large", format!("{{{amount}}} > 100")),
    ]
    .map(|(name, formula)| {
        let id = field(&mut b.w, &b.t, name, Kind::Formula);
        b.edit(SetFieldFormula {
            block: b.t.clone(),
            field: id.clone(),
            formula,
        });
        id
    });
    let conditions = vec![
        filter(&double, Above(Number(100.))),
        filter(&date, Below(Date("2026-11-01".into()))),
        filter(&b.category, IsNot(Select(b.review.clone()))),
    ];
    let trigger = b.changed(&amount);
    create(
        &mut b.w,
        rule(
            trigger,
            conditions,
            vec![notify(&format!("{{{amount}}} doubles to {{{double}}}"))],
        ),
    )
    .unwrap();
    let first = b.row();
    b.set(&first, &date, Date("2026-10-01".into()));
    assert!(b.set(&first, &amount, Number(50.)).ran.is_empty());
    let last = b.row();
    b.set(&last, &date, Date("2026-12-01".into()));
    assert!(b.set(&last, &amount, Number(90.)).ran.is_empty());
    b.set(&last, &date, Date("2026-10-01".into()));
    assert_eq!(
        b.set(&last, &amount, Number(300.)).ran[0].notices,
        ["300 doubles to 600"]
    );
    set_cell(
        &mut b.w,
        &b.t,
        &first,
        &b.category,
        Select(b.review.clone()),
    );
    assert!(b.set(&first, &amount, Number(80.)).ran.is_empty());
    let r = b.row();
    b.set(&r, &amount, Number(20.));
    assert_eq!(
        b.w.formula_last_values(&b.t).unwrap(),
        [
            (double, Value::Number(40.)),
            (label, Value::Text("big".into())),
            (large, Value::Bool(false))
        ]
    );
}

#[test]
fn copy_steps_require_matching_types_and_lose_removed_fields() {
    let mut b = Budget::new();
    let (to, name) = sheet(&mut b.w, &b.private, "Months");
    let spent = field(&mut b.w, &to, "Spent", Kind::Number);
    let trigger = b.changed(&b.amount);
    let copy = |from| {
        rule(
            trigger.clone(),
            vec![],
            vec![Step::AddRow {
                table: to.clone(),
                cells: vec![
                    (name.clone(), CellInput::Trigger(from)),
                    (spent.clone(), CellInput::Trigger(b.amount.clone())),
                ],
            }],
        )
    };
    for wrong in [&b.category, &b.amount] {
        assert_eq!(create(&mut b.w, copy(wrong.clone())), Err(Error::WrongKind));
    }
    create(&mut b.w, copy(b.name.clone())).unwrap();
    let r = b.row();
    set_cell(&mut b.w, &b.t, &r, &b.name, Text("Rent".into()));
    set_cell(&mut b.w, &b.t, &r, &b.amount, Number(950.));
    let rows = b.w.rows(&to, &all()).unwrap().rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].cell(&name), Some(&Text("Rent".into())));
    assert_eq!(rows[0].cell(&spent), Some(&Number(950.)));
    b.edit(RemoveField {
        block: b.t.clone(),
        field: b.name.clone(),
    });
    let broken = b.w.automations().unwrap().remove(0);
    assert!(!broken.on && matches!(broken.attention, Some(Attention::FieldRemoved { .. })));
    assert_eq!(
        broken.setup.steps,
        [Step::AddRow {
            table: to,
            cells: vec![(spent, CellInput::Trigger(b.amount))]
        }
        .into()]
    );
}

#[test]
fn an_added_row_links_to_the_row_that_started_it() {
    let mut b = Budget::new();
    let (to, name) = sheet(&mut b.w, &b.private, "Receipts");
    let link = field(&mut b.w, &to, "Expense", Kind::Link);
    let points_at = |table: &BlockId| SetFieldLink {
        block: to.clone(),
        field: link.clone(),
        table: Some(table.clone()),
    };
    let add = |table: &BlockId, field: &FieldId| {
        rule(
            b.changed(&b.amount),
            vec![],
            vec![Step::AddRow {
                table: table.clone(),
                cells: vec![(field.clone(), CellInput::TriggerRow)],
            }],
        )
    };
    let (setup, wrong) = (add(&to, &link), [add(&to, &name), add(&b.t, &b.category)]);
    for wrong in wrong {
        assert_eq!(create(&mut b.w, wrong), Err(Error::WrongKind));
    }
    assert_eq!(create(&mut b.w, setup.clone()), Err(Error::WrongKind));
    b.edit(points_at(&to));
    assert_eq!(create(&mut b.w, setup.clone()), Err(Error::WrongKind));
    b.edit(points_at(&b.t));
    create(&mut b.w, setup).unwrap();

    let [_, r, _] = [(); 3].map(|()| b.row());
    assert!(
        b.set(&r, &b.amount.clone(), Number(5.)).ran[0]
            .outcome
            .is_ok()
    );
    let rows = b.w.rows(&to, &all()).unwrap().rows;
    let linked: Vec<_> = rows.iter().map(|row| row.cell(&link)).collect();
    assert_eq!(linked, [Some(&Links(vec![r.clone()]))]);

    b.edit(points_at(&to));
    let failed = b.set(&r, &b.amount.clone(), Number(6.));
    let reason = "step 1 uses a field whose type was changed";
    assert_eq!(failed.ran[0].outcome, Err(Error::Refused(reason.into())));
    assert_eq!(b.w.rows(&to, &all()).unwrap().rows.len(), 1);
}

#[test]
fn a_run_that_would_copy_too_much_text_changes_nothing_and_says_so() {
    let mut b = Budget::new();
    let (to, _) = sheet(&mut b.w, &b.private, "Copies");
    let targets: Vec<FieldId> = (0..4)
        .map(|n| field(&mut b.w, &to, &format!("Copy {n}"), Kind::Text))
        .collect();
    let copies = |count: usize| {
        let from = CellInput::Trigger(b.name.clone());
        let cells = targets.iter().take(count).cloned();
        Step::AddRow {
            table: to.clone(),
            cells: cells.map(|to| (to, from.clone())).collect(),
        }
    };
    let told = |times: usize| notify(&format!("{{{}}}", b.name).repeat(times));
    let trigger = b.changed(&b.name);
    let ways = [
        (vec![copies(3)], true),
        (vec![copies(4)], false),
        (vec![copies(2), copies(2)], false),
        (vec![told(4)], false),
    ];
    let r = b.row();
    let name = b.name.clone();
    let text = "x".repeat(300 * 1024);
    for (steps, runs) in ways {
        let rule = create(&mut b.w, rule(trigger.clone(), vec![], steps)).unwrap();
        let rows = b.w.rows(&to, &all()).unwrap().count;
        let ran = b.set(&r, &name, Text(text.clone())).ran.remove(0);
        assert_eq!(ran.outcome.is_ok(), runs, "{:?}", ran.outcome.err());
        let added = b.w.rows(&to, &all()).unwrap().count - rows;
        assert_eq!((added, ran.notices.len()), (usize::from(runs), 0));
        b.set(&r, &name, Text("short".into()));
        b.edit(RemoveAutomation { automation: rule });
    }
}

#[test]
fn notices_show_the_names_of_linked_rows() {
    let mut b = Budget::new();
    let (people, name) = sheet(&mut b.w, &b.private, "People");
    let hosts = ["Ana", "Ben"].map(|person| {
        let id = row(&mut b.w, &people);
        set_cell(&mut b.w, &people, &id, &name, Text(person.into()));
        id
    });
    let link = field(&mut b.w, &b.t, "Hosts", Kind::Link);
    b.edit(SetFieldLink {
        block: b.t.clone(),
        field: link.clone(),
        table: Some(people),
    });
    let rule = rule(
        b.changed(&link),
        vec![],
        vec![notify(&format!("Hosts: {{{link}}}"))],
    );
    create(&mut b.w, rule).unwrap();
    let r = b.row();
    assert_eq!(
        b.set(&r, &link, Links(hosts.into())).ran[0].notices,
        ["Hosts: Ana, Ben"]
    );
}

#[test]
fn template_steps_validate_parent_and_title_and_recover_with_the_template() {
    let mut b = Budget::new();
    let template = page(&mut b.w, &b.private, "Monthly");
    let other = area(&mut b.w, "Work");
    let elsewhere = page(&mut b.w, &other, "Elsewhere");
    let make = |trigger, parent, title| {
        rule(
            trigger,
            vec![],
            vec![Step::CreatePage {
                template: template.clone(),
                area: b.private.clone(),
                parent,
                title,
                row: false,
            }],
        )
    };
    let name = b.name.clone();
    let trigger = b.changed(&name);
    let invalid = make(trigger.clone(), Some(elsewhere), None);
    assert_eq!(create(&mut b.w, invalid), Err(Error::NotFound));
    let invalid = make(trigger.clone(), None, Some(b.amount.clone()));
    assert_eq!(create(&mut b.w, invalid), Err(Error::WrongKind));
    let titled = create(&mut b.w, make(trigger, None, Some(name.clone()))).unwrap();
    let amount = b.amount.clone();
    let copy = make(b.changed(&amount), None, None);
    create(&mut b.w, copy).unwrap();
    let r = b.row();
    assert!(b.set(&r, &name, Text("Rent".into())).ran[0].outcome.is_ok());
    assert!(b.set(&r, &amount, Number(12.)).ran[0].outcome.is_ok());
    b.edit(SetAutomationRole {
        automation: titled.clone(),
        role: Template::CanView.id(),
    });
    assert_eq!(
        b.set(&r, &name, Text("Water".into())).ran[0].outcome,
        Err(Error::Denied {
            capability: Capability::Apply,
            table: "Private".into()
        })
    );
    assert_eq!(
        b.w.role_lacks(&titled),
        Ok(Some(RoleLack {
            capability: Capability::Apply,
            target: Target::Area(b.private.clone()),
            name: "Private".into()
        }))
    );
    let pages = b.w.pages(&b.private).unwrap();
    assert_eq!(
        pages
            .iter()
            .filter(|p| p.id != template)
            .map(|p| p.title.as_str())
            .collect::<Vec<_>>(),
        ["Rent", "Monthly"]
    );
    let before = b.w.automations().unwrap();
    assert_eq!(
        before
            .iter()
            .find(|a| a.id == titled)
            .unwrap()
            .last
            .as_ref()
            .unwrap()
            .pages,
        1
    );
    let deleted = b.edit(DeletePage { page: template });
    assert!(b.w.automations().unwrap().iter().all(|a| !a.on));
    b.w.revert(&owner(), &[deleted.action]).unwrap();
    assert_eq!(b.w.automations().unwrap(), before);
}

#[test]
fn template_steps_need_read_on_the_source_area_and_apply_on_each_table() {
    for (denied, capability) in [
        ("Shared", Capability::Read),
        ("Capabilities", Capability::Read),
        ("Months", Capability::Apply),
        ("Foreign", Capability::Apply),
    ] {
        let mut b = Budget::new();
        let template = match denied {
            "Shared" => {
                let shared = area(&mut b.w, denied);
                page(&mut b.w, &shared, "Monthly")
            }
            "Capabilities" => {
                created(&mut b.w, CreateCapabilities { id: None });
                let Created::Page(p) = created(&mut b.w, NewInstruction { id: None }) else {
                    panic!()
                };
                p
            }
            "Foreign" => {
                let p = page(&mut b.w, &b.private, "Monthly");
                let external = area(&mut b.w, "Other");
                let table = table_in_area(&mut b.w, &external, denied);
                b.edit(AddTableView {
                    page: p.clone(),
                    table,
                    title: denied.into(),
                    tabs: vec![],
                    after: None,
                });
                p
            }
            _ => {
                let p = page(&mut b.w, &b.private, "Monthly");
                let t = table(&mut b.w, &p, denied).0;
                b.edit(ProtectTable {
                    table: t,
                    roles: vec![Template::CanEdit.id()],
                });
                p
            }
        };
        let grant = Grant {
            target: Target::Area(b.private.clone()),
            allows: EDIT,
        };
        let role = role(&mut b.w, vec![grant], Sensitive::ALL.into());
        let name = b.name.clone();
        let step = Step::CreatePage {
            template,
            area: b.private.clone(),
            title: None,
            parent: None,
            row: false,
        };
        let setup = rule(b.changed(&name), vec![], vec![step]);
        let automation = create(&mut b.w, setup).unwrap();
        assert_eq!(b.w.role_lacks(&automation), Ok(None));
        b.edit(SetAutomationRole {
            automation: automation.clone(),
            role,
        });
        let lack = b.w.role_lacks(&automation).unwrap().unwrap();
        assert_eq!((lack.capability, lack.name.as_str()), (capability, denied));
        let before = b.w.pages(&b.private).unwrap();
        let r = b.row();
        assert_eq!(
            b.set(&r, &name, Text("Rent".into())).ran[0].outcome,
            Err(Error::Denied {
                capability,
                table: denied.into()
            })
        );
        assert_eq!(b.w.pages(&b.private).unwrap(), before);
    }
}

#[test]
fn what_an_automation_writes_is_found_and_counted_where_it_shows() {
    let mut b = Budget::new();
    let page = page(&mut b.w, &b.private.clone(), "Report");
    let (to, name) = sheet(&mut b.w, &b.private, "Months");
    let spent = field(&mut b.w, &to, "Spent", Kind::Number);
    let (trips, _) = sheet(&mut b.w, &b.private, "Trips");
    let paid = field(&mut b.w, &trips, "Paid", Kind::Link);
    let r = b.row();
    b.edit(SetFieldLink {
        block: trips.clone(),
        field: paid.clone(),
        table: Some(b.t.clone()),
    });
    let trip = row(&mut b.w, &trips);
    set_cell(&mut b.w, &trips, &trip, &paid, Links(vec![r.clone()]));
    let (text, _) = section(&mut b.w, &page, None, "Spent: ");
    b.edit(EditSection {
        page: page.clone(),
        block: text.clone(),
        edits: vec![SectionEdit::Value {
            at: 8,
            formula: format!("SUM({{{to}.{spent}}})"),
        }],
    });
    let steps = vec![
        Set {
            field: b.name.clone(),
            value: Text("Overdue".into()),
        },
        Step::AddRow {
            table: to.clone(),
            cells: vec![
                (name, CellInput::Value(Text("Flagged".into()))),
                (spent, CellInput::Trigger(b.amount.clone())),
            ],
        },
    ];
    let rule = rule(b.changed(&b.amount), vec![], steps);
    create(&mut b.w, rule).unwrap();
    let amount = b.amount.clone();
    let ran = b.set(&r, &amount, Number(950.)).ran;
    let mut found = |words: &str, found| -> Vec<String> {
        let hits = b.w.search(words, found, 10).unwrap();
        let holder = |id: String| id.split(['/', '#']).next().unwrap().to_owned();
        hits.into_iter().map(|hit| holder(hit.id)).collect()
    };
    let mut overdue = found("overdue", Found::Row);
    overdue.sort();
    let mut expected = vec![b.t.to_string(), trips.to_string()];
    expected.sort();
    assert_eq!(overdue, expected);
    assert_eq!(found("flagged", Found::Row), [to.to_string()]);
    assert_eq!(found("950", Found::Text), [text.to_string()]);
    let shown = paragraphs(&mut b.w, &page, &text).unwrap();
    assert_eq!(shown, ["Spent: 950"]);
    assert!(ran[0].changed.contains(&Changed::Block(page, text)));
}

#[test]
fn a_template_step_fills_the_page_of_the_row_and_never_a_written_one() {
    let mut b = Budget::new();
    let template = page(&mut b.w, &b.private, "Bug report");
    section(&mut b.w, &template, None, "Steps to reproduce");
    let other = area(&mut b.w, "Other");
    let step = Step::CreatePage {
        template,
        area: other,
        parent: None,
        title: None,
        row: true,
    };
    let name = b.name.clone();
    let setup = rule(b.changed(&name), vec![], vec![step.clone()]);
    let automation = create(&mut b.w, setup).unwrap();
    let pages = b.w.pages(&b.private).unwrap().len();
    let r = b.row();
    let filled = b.w.row_page(&b.t, &r).unwrap();
    let last = |w: &mut Workspace| w.automations().unwrap()[0].last.clone().unwrap();

    let ran = b.set(&r, &name, Text("Rent".into())).ran;
    assert!(ran[0].outcome.is_ok());
    assert_eq!(texts(&mut b.w, &filled), [["Steps to reproduce"]]);
    assert_eq!((last(&mut b.w).pages, last(&mut b.w).kept), (1, 0));
    assert!(b.w.rows(&b.t, &all()).unwrap().rows[0].page);
    assert_eq!(
        b.w.search("reproduce", liquid_core::Found::Text, 9)
            .unwrap()
            .len(),
        2
    );
    section(&mut b.w, &filled, None, "Seen on a Mac");

    b.set(&r, &name, Text("Water".into()));
    let written = [["Seen on a Mac"], ["Steps to reproduce"]];
    assert_eq!(texts(&mut b.w, &filled), written);
    assert_eq!((last(&mut b.w).pages, last(&mut b.w).kept), (0, 1));
    assert_eq!(b.w.pages(&b.private).unwrap().len(), pages);

    b.edit(ProtectTable {
        table: b.t.clone(),
        roles: vec![],
    });
    let grant = Grant {
        target: Target::Area(b.private.clone()),
        allows: EDIT,
    };
    let role = role(&mut b.w, vec![grant], Sensitive::ALL.into());
    b.edit(SetAutomationRole { automation, role });
    let r = b.row();
    assert_eq!(
        b.set(&r, &name, Text("Gas".into())).ran[0].outcome,
        Err(Error::Denied {
            capability: Capability::Apply,
            table: "Expenses".into()
        })
    );
    let refused = b.w.row_page(&b.t, &r).unwrap();
    assert!(texts(&mut b.w, &refused).is_empty());
    let rows = b.w.rows(&b.t, &all()).unwrap().rows;
    let marked: Vec<bool> = rows.iter().map(|row| row.page).collect();
    assert_eq!(marked, [true, false]);
    let stored = serde_json::to_value(&step).unwrap();
    let mut old = stored.clone();
    old["CreatePage"].as_object_mut().unwrap().remove("row");
    let Step::CreatePage { row, .. } = serde_json::from_value(old).unwrap() else {
        panic!()
    };
    assert!(!row);
}

#[test]
fn a_removed_title_field_does_not_stop_a_step_that_fills_the_page_of_the_row() {
    let mut b = Budget::new();
    let template = page(&mut b.w, &b.private, "Bug report");
    let summary = field(&mut b.w, &b.t, "Summary", Kind::Text);
    let step = |row| Step::CreatePage {
        template: template.clone(),
        area: b.private.clone(),
        parent: None,
        title: Some(summary.clone()),
        row,
    };
    let steps = [step(true), step(false)];
    let name = b.name.clone();
    for step in steps {
        let setup = rule(b.changed(&name), vec![], vec![step]);
        create(&mut b.w, setup).unwrap();
    }
    b.edit(RemoveField {
        block: b.t.clone(),
        field: summary.clone(),
    });
    let on: Vec<bool> = b.w.automations().unwrap().iter().map(|a| a.on).collect();
    assert_eq!(on, [true, false]);
}

#[test]
fn only_a_persons_change_starts_an_automation() {
    let mut b = Budget::new();
    let review = Set {
        field: b.category.clone(),
        value: Select(b.review.clone()),
    };
    for trigger in [RowAdded(b.t.clone()), b.changed(&b.amount)] {
        create(&mut b.w, rule(trigger, vec![], vec![review.clone()])).unwrap();
    }
    let runs = |w: &mut Workspace| {
        let kept = w.history(None, 200).unwrap();
        let run = |a: &&liquid_core::Action| matches!(a.operation, Operation::Run { .. });
        kept.iter().filter(run).count()
    };
    let (t, amount, category) = (b.t.clone(), b.amount.clone(), b.category.clone());
    let only_amount = |w: &mut Workspace, expected: f64| {
        let row = w.rows(&t, &all()).unwrap().rows.remove(0);
        assert_eq!(row.cell(&amount), Some(&Number(expected)));
        assert_eq!(row.cell(&category), None, "Amount {expected}");
    };
    let scribe = scribe(&mut b.w, Template::CanManage);
    let add = json!({"table": "Expenses", "set": ["Amount=1"]});
    let added = b.w.cli(scribe.clone(), "row add", add).unwrap().0;
    only_amount(&mut b.w, 1.);
    let set = json!({"table": "Expenses", "rows": [added["row"]], "set": ["Amount=2"]});
    b.w.cli(scribe.clone(), "row set", set).unwrap();
    only_amount(&mut b.w, 2.);
    assert_eq!(runs(&mut b.w), 0);
    assert!(entries(&mut b.w)[..2].iter().all(|entry| entry.quiet));

    let suggest = Grant {
        target: Target::Workspace,
        allows: SUGGEST,
    };
    let suggest = role(&mut b.w, vec![suggest], vec![]);
    set_agent_role(&mut b.w, suggest);
    let set = json!({"table": "Expenses", "rows": [added["row"]], "set": ["Amount=3"]});
    b.w.cli(scribe, "row set", set).unwrap();
    let held = b.w.proposals().unwrap().remove(0).id;
    let approved = b.w.approve(&owner(), &Permission::Owner, &held).unwrap();
    assert!(approved.ran.is_empty());
    only_amount(&mut b.w, 3.);
    b.w.undo(&owner()).unwrap().unwrap();
    only_amount(&mut b.w, 2.);
    b.w.redo(&owner()).unwrap().unwrap();
    only_amount(&mut b.w, 3.);
    assert_eq!(runs(&mut b.w), 0);

    let row = RowId::parse(added["row"].as_str().unwrap()).unwrap();
    let amount = b.amount.clone();
    assert_eq!(b.set(&row, &amount, Number(4.)).ran.len(), 1);
    assert!(!entries(&mut b.w)[1].quiet);
    let added = AddRow {
        block: b.t.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let added = apply(&mut b.w, added).unwrap();
    assert_eq!(added.ran.len(), 1, "a person's new row starts one too");
    let rows = b.w.rows(&b.t, &all()).unwrap().rows;
    let review = Select(b.review.clone());
    assert_eq!(rows.last().unwrap().cell(&b.category), Some(&review));
}
