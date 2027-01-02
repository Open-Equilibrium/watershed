use crate::common;

use common::*;
use liquid_core::{
    Applied, AreaId, Attention, AutomationId, AutomationSetup, BlockId, Capability,
    Cell::{self, *},
    CellInput, Error, FieldId, FieldKind as Kind, Filter, MAX_AUTOMATION_TEXT, MAX_CONDITIONS,
    Match::*,
    MovingDate,
    Mutation::{self, *},
    Operation, OptionId, Permission, RowId, SectionEdit, Sensitive,
    Step::{self, Set},
    Target, Template,
    Trigger::{self, *},
    Value,
};
use serde_json::json;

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
    let create = CreateAutomation {
        setup: Box::new(setup),
    };
    let made = apply(w, create)?.created;
    Ok(id_of!(Automation, made.unwrap()))
}

fn sheet(w: &mut Workspace, area: &AreaId, name: &str) -> (BlockId, FieldId) {
    let (t, name) = titled_table(w, area, name);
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
        self.edit(cell_change(&self.t, row, field, value))
    }
}

#[test]
fn unfinished_edits_leave_the_running_rule_intact_until_an_explicit_clear() {
    let mut b = Budget::new();
    let mut setup = b.flag();
    let automation = create(&mut b.w, setup.clone()).unwrap();
    let row = b.row();
    let edit = |setup| SetAutomation {
        automation: automation.clone(),
        setup: Box::new(setup),
    };
    setup.steps[0].act = Set {
        field: b.category.clone(),
        value: Cell::Empty,
    };
    setup.steps[1].act = notify("  ");
    assert!(matches!(
        apply(&mut b.w, edit(setup.clone())),
        Err(Error::Refused(_))
    ));
    assert_eq!(
        b.set(&row, &b.amount.clone(), Number(600.)).ran[0].notices,
        ["600 spent"]
    );
    setup.steps.pop();
    b.edit(edit(setup));
    b.set(&row, &b.amount.clone(), Number(700.));
    assert_eq!(
        b.w.rows(&b.t, &all()).unwrap().rows[0].cell(&b.category),
        None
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
    let on = switch_on(&id);
    b.edit(on.clone());
    b.edit(remove_field(&b.t, &b.amount));
    let mut broken =
        b.w.automations()
            .unwrap()
            .into_iter()
            .find(|a| a.id == id)
            .unwrap();
    assert!(!broken.on && broken.setup.conditions.is_empty());
    assert!(
        matches!(&broken.attention, Some(Attention::FieldRemoved { field, .. }) if field == "Amount")
    );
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
        b.edit(formula_change(&b.t, &id, &formula));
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
    let report = page(&mut b.w, &b.private, "Report");
    let (text, _) = section(&mut b.w, &report, None, "Spent: ");
    b.edit(EditSection {
        page: report,
        block: text,
        edits: vec![SectionEdit::Value {
            at: 8,
            formula: format!("SUM({{{to}.{spent}}})"),
        }],
    });
    let r = b.row();
    set_cell(&mut b.w, &b.t, &r, &b.name, Text("Rent".into()));
    set_cell(&mut b.w, &b.t, &r, &b.amount, Number(950.));
    let rows = b.w.rows(&to, &all()).unwrap().rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].cell(&name), Some(&Text("Rent".into())));
    assert_eq!(rows[0].cell(&spent), Some(&Number(950.)));
    let hits = b.w.search("950", liquid_core::Found::Text, 9).unwrap();
    assert_eq!(hits.len(), 1, "the shown sum is found");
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
    let points_at = |table: &BlockId| link_change(&to, &link, table);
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
    b.edit(role_change(&titled, Template::CanView.id()));
    assert_eq!(
        b.set(&r, &name, Text("Water".into())).ran[0].outcome,
        Err(Error::Denied {
            capability: Capability::Apply,
            table: "Private".into()
        })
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
            .failed,
        Some(liquid_core::RunFailure::MayNotChange)
    );
    let deleted = b.edit(DeletePage { page: template });
    assert!(b.w.automations().unwrap().iter().all(|a| !a.on));
    b.w.revert(&owner(), &[deleted.action]).unwrap();
    assert_eq!(b.w.automations().unwrap(), before);

    let summary = field(&mut b.w, &b.t, "Summary", Kind::Text);
    let fills = Step::CreatePage {
        template: page(&mut b.w, &b.private, "Bug report"),
        area: b.private.clone(),
        parent: None,
        title: Some(summary.clone()),
        row: true,
    };
    let trigger = b.changed(&name);
    let filling = create(&mut b.w, rule(trigger, vec![], vec![fills])).unwrap();
    b.edit(RemoveField {
        block: b.t.clone(),
        field: summary,
    });
    let known = b.w.automations().unwrap();
    assert!(known.iter().any(|a| a.id == filling && a.on));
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
                id_of!(Page, created(&mut b.w, NewInstruction { id: None }))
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
        let grant = grant(Target::Area(b.private.clone()), EDIT);
        let role = role(&mut b.w, vec![grant], Sensitive::ALL.into());
        let name = b.name.clone();
        let step = page_step(&template, &b.private, false);
        let setup = rule(b.changed(&name), vec![], vec![step]);
        let automation = create(&mut b.w, setup).unwrap();
        b.edit(SetAutomationRole {
            automation: automation.clone(),
            role,
        });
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

        let kept = |b: &mut Budget| {
            let listed = b.w.automations().unwrap().remove(0);
            (b.w.stop_reason(&listed).unwrap(), listed.on)
        };
        let does = match capability {
            Capability::Read => "read",
            _ => "change",
        };
        let reason = format!("its Role may not {does} something it uses");
        assert_eq!(kept(&mut b), (Some(reason), true));
        let role = Template::CanManage.id();
        b.edit(SetAutomationRole { automation, role });
        assert!(b.set(&r, &name, Text("Gas".into())).ran[0].outcome.is_ok());
        assert_eq!(kept(&mut b), (None, true));
    }
}

#[test]
fn a_template_step_fills_the_page_of_the_row_and_never_a_written_one() {
    let mut b = Budget::new();
    let template = page(&mut b.w, &b.private, "Bug report");
    section(&mut b.w, &template, None, "Steps to reproduce");
    let other = area(&mut b.w, "Other");
    let step = page_step(&template, &other, true);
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
    let grant = grant(Target::Area(b.private.clone()), EDIT);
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
    let mut old = stored;
    old["CreatePage"].as_object_mut().unwrap().remove("row");
    let Step::CreatePage { row, .. } = serde_json::from_value(old).unwrap() else {
        panic!()
    };
    assert!(!row);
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

    let suggest = grant(Target::Workspace, SUGGEST);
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
    let added = apply(&mut b.w, new_row(&b.t, Vec::new())).unwrap();
    assert_eq!(added.ran.len(), 1, "a person's new row starts one too");
    let rows = b.w.rows(&b.t, &all()).unwrap().rows;
    let review = Select(b.review.clone());
    assert_eq!(rows.last().unwrap().cell(&b.category), Some(&review));
}

#[test]
fn undoing_a_notification_revert_leaves_the_row_alone() {
    let mut b = Budget::new();
    create(
        &mut b.w,
        rule(RowAdded(b.t.clone()), vec![], vec![notify("New")]),
    )
    .unwrap();
    b.row();
    let run = entries(&mut b.w).remove(0);
    b.w.revert(&owner(), &run.actions).unwrap();
    b.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(b.w.rows(&b.t, &all()).unwrap().rows.len(), 1);
    let listed = b.w.automations().unwrap();
    assert!(b.w.reverted_runs(&listed).unwrap().is_empty());
}

#[test]
fn moving_a_rule_that_loses_only_a_step_condition_switches_it_off() {
    let mut b = Budget::new();
    let mut setup = rule(RowAdded(b.t), vec![], vec![notify("Approved")]);
    setup.steps[0]
        .only_if
        .push(filter(&b.amount, Above(Number(500.))));
    let automation = create(&mut b.w, setup.clone()).unwrap();
    let (to, _) = sheet(&mut b.w, &b.private, "Trips");
    setup.trigger = Some(RowAdded(to));
    setup.steps[0].only_if.clear();
    apply(
        &mut b.w,
        SetAutomation {
            automation,
            setup: Box::new(setup),
        },
    )
    .unwrap();
    assert!(!b.w.automations().unwrap()[0].on);
}

#[test]
fn a_move_that_brings_its_own_conditions_stays_on() {
    let mut b = Budget::new();
    let mut setup = rule(
        RowAdded(b.t),
        vec![filter(&b.amount, Above(Number(500.)))],
        vec![notify("Approved")],
    );
    let automation = create(&mut b.w, setup.clone()).unwrap();
    let (to, _) = sheet(&mut b.w, &b.private, "Trips");
    let cost = field(&mut b.w, &to, "Cost", Kind::Number);
    setup.trigger = Some(RowAdded(to));
    setup.conditions = vec![filter(&cost, Above(Number(500.)))];
    apply(
        &mut b.w,
        SetAutomation {
            automation,
            setup: Box::new(setup),
        },
    )
    .unwrap();
    assert!(b.w.automations().unwrap()[0].on);
}

#[test]
fn a_batch_or_paste_starts_a_rule_only_for_a_net_change() {
    let mut b = Budget::new();
    let row = b.row();
    let setup = rule(b.changed(&b.amount), vec![], vec![notify("Changed")]);
    create(&mut b.w, setup).unwrap();
    for paste in [false, true] {
        for (end, runs) in [(Number(1.), 1), (Number(1.), 0), (Cell::Empty, 1)] {
            let cells = vec![(b.amount.clone(), Number(2.)), (b.amount.clone(), end)];
            let edit = if paste {
                let mut table = liquid_core::TableChange::of(b.t.clone());
                table
                    .rows
                    .push(liquid_core::RowChange::of(row.clone(), cells));
                ChangeTables {
                    tables: vec![table],
                }
            } else {
                SetRows {
                    block: b.t.clone(),
                    sets: vec![(vec![row.clone()], cells)],
                    placed: None,
                }
            };
            assert_eq!(b.edit(edit).ran.len(), runs);
        }
    }
}
