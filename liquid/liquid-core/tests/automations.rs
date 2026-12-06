#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, Allows, Applied, AreaId, Attention, AutomationId, AutomationSetup, BlockId, Capability,
    Cell, CellInput, Changed, Created, Error, FieldId, FieldKind, Filter, Grant,
    MAX_AUTOMATION_TEXT, MAX_CONDITIONS, Match, Mutation, Operation, OptionId, Origin, PageId,
    PersonId, Place, Request, RoleId, RoleSetup, RowId, Sensitive, Step, Target, Template, Trigger,
    Value,
};

fn setup(name: &str, trigger: Trigger, steps: Vec<Step>) -> AutomationSetup {
    AutomationSetup {
        name: name.into(),
        trigger: Some(trigger),
        conditions: Vec::new(),
        steps,
    }
}

fn notify(message: &str) -> Step {
    Step::Notify {
        message: message.into(),
    }
}

fn created_row(applied: &Applied) -> RowId {
    match &applied.created {
        Some(Created::Row(row)) => row.clone(),
        other => panic!("a row, got {other:?}"),
    }
}

struct Budget {
    workspace: Workspace,
    expenses: BlockId,
    months: BlockId,
    item: FieldId,
    amount: FieldId,
    category: FieldId,
    review: OptionId,
    month_name: FieldId,
    summarize: FieldId,
}

impl Budget {
    fn new() -> Self {
        let mut workspace = workspace();
        let area = area(&mut workspace, "Private");
        let table = |workspace: &mut Workspace, name: &str| {
            let Created::Table(table) = created(
                workspace,
                Mutation::CreateTable {
                    area: area.clone(),
                    name: name.into(),
                },
            ) else {
                panic!("a Table")
            };
            table
        };
        let expenses = table(&mut workspace, "Expenses");
        let months = table(&mut workspace, "Months");
        let item = workspace.database(&expenses).unwrap().unwrap().fields[0]
            .id
            .clone();
        let month_name = workspace.database(&months).unwrap().unwrap().fields[0]
            .id
            .clone();
        let amount = field(&mut workspace, &expenses, "Amount", FieldKind::Number);
        let category = field(&mut workspace, &expenses, "Category", FieldKind::Select);
        let summarize = field(&mut workspace, &months, "Summarize", FieldKind::Button);
        let Created::Option(review) = created(
            &mut workspace,
            Mutation::AddOption {
                block: expenses.clone(),
                field: category.clone(),
                name: "Review".into(),
                color: 4,
            },
        ) else {
            panic!("an option")
        };
        Self {
            workspace,
            expenses,
            months,
            item,
            amount,
            category,
            review,
            month_name,
            summarize,
        }
    }

    fn edit(&mut self, mutation: Mutation) -> Result<Applied, Error> {
        apply(&mut self.workspace, mutation)
    }

    fn add_row(&mut self, table: &BlockId) -> Applied {
        self.edit(Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        })
        .unwrap()
    }

    fn expense(&mut self) -> RowId {
        let expenses = self.expenses.clone();
        created_row(&self.add_row(&expenses))
    }

    fn set(&mut self, row: &RowId, field: &FieldId, value: Cell) -> Applied {
        self.edit(Mutation::SetCell {
            block: self.expenses.clone(),
            row: row.clone(),
            field: field.clone(),
            value,
        })
        .unwrap()
    }

    fn create(&mut self, setup: AutomationSetup) -> Result<AutomationId, Error> {
        match self
            .edit(Mutation::CreateAutomation {
                setup: Box::new(setup),
            })?
            .created
        {
            Some(Created::Automation(automation)) => Ok(automation),
            other => panic!("an Automation, got {other:?}"),
        }
    }

    fn flag_large(&self) -> AutomationSetup {
        AutomationSetup {
            conditions: vec![Filter {
                field: self.amount.clone(),
                matches: Match::Above(Cell::Number(500.0)),
            }],
            ..setup(
                "Flag large expenses",
                Trigger::FieldChanged(self.expenses.clone(), self.amount.clone()),
                vec![
                    Step::Set {
                        field: self.category.clone(),
                        value: Cell::Select(self.review.clone()),
                    },
                    notify(&format!("Large expense: {{{}}}", self.item)),
                ],
            )
        }
    }

    fn cell(&mut self, row: &RowId, field: &FieldId) -> Cell {
        let expenses = self.expenses.clone();
        self.workspace
            .rows(&expenses, &all())
            .unwrap()
            .rows
            .into_iter()
            .find(|found| &found.id == row)
            .unwrap()
            .cell(field)
            .cloned()
            .unwrap_or(Cell::Empty)
    }

    fn count(&mut self, table: &BlockId) -> usize {
        self.workspace.rows(table, &all()).unwrap().count
    }
}

#[test]
fn a_change_that_meets_the_conditions_runs_the_steps_as_the_automation() {
    let mut budget = Budget::new();
    let flag = budget.create(budget.flag_large()).unwrap();
    let echo = setup(
        "Echo",
        Trigger::FieldChanged(budget.expenses.clone(), budget.category.clone()),
        vec![notify("Category changed")],
    );
    budget.create(echo).unwrap();
    let (item, amount, category) = (
        budget.item.clone(),
        budget.amount.clone(),
        budget.category.clone(),
    );
    let rent = budget.expense();
    budget.set(&rent, &item, Cell::Text("Rent".into()));

    let small = budget.set(&rent, &amount, Cell::Number(120.0));
    assert!(small.ran.is_empty());
    assert_eq!(budget.cell(&rent, &category), Cell::Empty);

    let large = budget.set(&rent, &amount, Cell::Number(950.0));
    assert_eq!(
        large.ran.len(),
        1,
        "the change an automation makes starts no other"
    );
    let ran = &large.ran[0];
    assert_eq!(ran.automation, flag);
    assert_eq!(ran.notices, ["Large expense: Rent"]);
    assert!(
        ran.changed
            .contains(&Changed::Table(budget.expenses.clone()))
    );
    let action = ran.outcome.clone().unwrap();
    assert_eq!(
        budget.cell(&rent, &category),
        Cell::Select(budget.review.clone())
    );

    let history = budget.workspace.history(None, 1).unwrap();
    assert_eq!(history[0].id, action);
    assert_eq!(history[0].actor, Actor::Automation(flag.clone()));
    assert_eq!(history[0].origin, Origin::Automation);
    assert_eq!(
        history[0].operation,
        Operation::Run {
            automation: flag.clone(),
            cause: Some(large.action.clone()),
        }
    );
    let automation = budget.workspace.automations().unwrap().remove(0);
    let last = automation.last.unwrap();
    assert_eq!((last.set, last.added, last.notified), (1, 0, 1));
    assert_eq!(automation.owner, Some(budget.expenses.clone()));
}

#[test]
fn a_row_moved_into_a_group_runs_the_field_changed_automations() {
    let mut budget = Budget::new();
    let (expenses, category, review) = (
        budget.expenses.clone(),
        budget.category.clone(),
        budget.review.clone(),
    );
    budget
        .create(setup(
            "Echo",
            Trigger::FieldChanged(expenses.clone(), category.clone()),
            vec![notify("Category changed")],
        ))
        .unwrap();
    let rent = budget.expense();
    let bus = budget.expense();
    let moved = budget
        .edit(Mutation::MoveRow {
            block: expenses,
            row: rent.clone(),
            place: Place::After(bus),
            group: Some((category.clone(), Cell::Select(review.clone()))),
        })
        .unwrap();
    assert_eq!(moved.ran.len(), 1);
    assert_eq!(moved.ran[0].notices, ["Category changed"]);
    assert_eq!(budget.cell(&rent, &category), Cell::Select(review));
}

#[test]
fn a_new_row_runs_the_automations_of_its_table_and_a_step_adds_rows_elsewhere() {
    let mut budget = Budget::new();
    let note = setup(
        "Log new expense",
        Trigger::RowAdded(budget.expenses.clone()),
        vec![Step::AddRow {
            table: budget.months.clone(),
            cells: vec![(
                budget.month_name.clone(),
                CellInput::Value(Cell::Text("New expense".into())),
            )],
        }],
    );
    let note = budget.create(note).unwrap();
    assert_eq!(budget.workspace.automations().unwrap()[0].owner, None);

    let expenses = budget.expenses.clone();
    let months = budget.months.clone();
    let applied = budget.add_row(&expenses);
    assert_eq!(applied.ran.len(), 1);
    assert!(
        applied.ran[0]
            .changed
            .contains(&Changed::Table(months.clone()))
    );
    assert_eq!(budget.count(&months), 1);
    assert!(budget.add_row(&months).ran.is_empty());

    budget
        .edit(Mutation::SetAutomationOn {
            automation: note.clone(),
            on: false,
        })
        .unwrap();
    assert!(budget.add_row(&expenses).ran.is_empty());
    budget
        .edit(Mutation::RemoveAutomation { automation: note })
        .unwrap();
    assert!(budget.workspace.automations().unwrap().is_empty());
}

#[test]
fn a_button_field_runs_its_automations_and_holds_no_value() {
    let mut budget = Budget::new();
    let summary = setup(
        "Monthly summary",
        Trigger::Clicked(budget.months.clone(), budget.summarize.clone()),
        vec![notify("Summarized")],
    );
    budget.create(summary).unwrap();
    let months = budget.months.clone();
    let october = created_row(&budget.add_row(&months));

    let ran = budget
        .workspace
        .press(&owner(), &months, &october, &budget.summarize)
        .unwrap();
    assert_eq!(ran.len(), 1);
    assert_eq!(ran[0].notices, ["Summarized"]);
    assert!(ran[0].outcome.is_ok());

    assert_eq!(
        budget
            .workspace
            .press(&owner(), &months, &october, &budget.amount)
            .unwrap_err(),
        Error::NotFound
    );
    let stranger = Actor::Person(PersonId::new("someone"));
    assert_eq!(
        budget
            .workspace
            .press(&stranger, &months, &october, &budget.summarize)
            .unwrap_err(),
        Error::NotAllowed
    );
    let value = Mutation::SetCell {
        block: months.clone(),
        row: october,
        field: budget.summarize.clone(),
        value: Cell::Text("x".into()),
    };
    assert_eq!(budget.edit(value).unwrap_err(), Error::WrongKind);
    let mut on_button = budget.flag_large();
    on_button.trigger = Some(Trigger::RowAdded(months));
    on_button.conditions = vec![Filter {
        field: budget.summarize.clone(),
        matches: Match::NotEmpty,
    }];
    on_button.steps.clear();
    assert_eq!(budget.create(on_button).unwrap_err(), Error::WrongKind);
}

#[test]
fn test_runs_an_automation_once_on_the_last_row() {
    let mut budget = Budget::new();
    let flag = budget.create(budget.flag_large()).unwrap();
    assert_eq!(
        budget.workspace.test(&owner(), &flag).unwrap_err(),
        Error::NotFound
    );
    let amount = budget.amount.clone();
    let first = budget.expense();
    let last = budget.expense();
    budget.set(&first, &amount, Cell::Number(10.0));
    budget.set(&last, &amount, Cell::Number(10.0));

    let ran = budget.workspace.test(&owner(), &flag).unwrap();
    assert!(ran.outcome.is_ok());
    let category = budget.category.clone();
    assert_eq!(
        budget.cell(&last, &category),
        Cell::Select(budget.review.clone())
    );
    assert_eq!(budget.cell(&first, &category), Cell::Empty);
}

#[test]
fn a_setup_must_name_fields_of_the_right_kind_and_stay_within_bounds() {
    let mut budget = Budget::new();
    let expenses = budget.expenses.clone();
    let formula = field(&mut budget.workspace, &expenses, "Left", FieldKind::Formula);
    let flag = |budget: &Budget| budget.flag_large();
    let mut broken = Vec::new();
    let mut setup = flag(&budget);
    setup.trigger = Some(Trigger::Clicked(expenses.clone(), budget.amount.clone()));
    broken.push((setup, Error::WrongKind));
    let mut setup = flag(&budget);
    setup.trigger = Some(Trigger::FieldChanged(expenses.clone(), formula.clone()));
    broken.push((setup, Error::WrongKind));
    let mut setup = flag(&budget);
    setup.steps = vec![Step::Set {
        field: formula,
        value: Cell::Number(1.0),
    }];
    broken.push((setup, Error::WrongKind));
    let mut setup = flag(&budget);
    setup.steps = vec![Step::Set {
        field: budget.amount.clone(),
        value: Cell::Text("many".into()),
    }];
    broken.push((setup, Error::WrongKind));
    let mut setup = flag(&budget);
    setup.conditions = vec![Filter {
        field: budget.amount.clone(),
        matches: Match::Above(Cell::Text("x".into())),
    }];
    broken.push((setup, Error::WrongKind));
    let due = field(&mut budget.workspace, &expenses, "Due", FieldKind::Date);
    let mut setup = flag(&budget);
    setup.conditions = vec![Filter {
        field: due,
        matches: Match::Between("2026-01-01".into(), "2026-12-31".into()),
    }];
    broken.push((setup, Error::WrongKind));
    let mut setup = flag(&budget);
    setup.steps = vec![notify(&format!("{{{}}}", budget.summarize))];
    broken.push((setup, Error::NotFound));
    let mut setup = flag(&budget);
    setup.conditions = vec![setup.conditions[0].clone(); MAX_CONDITIONS + 1];
    broken.push((setup, Error::TooMany));
    let mut setup = flag(&budget);
    setup.trigger = None;
    broken.push((setup, Error::NotFound));
    let mut setup = flag(&budget);
    setup.steps = vec![Step::Set {
        field: budget.item.clone(),
        value: Cell::Text("x".repeat(MAX_AUTOMATION_TEXT + 1)),
    }];
    broken.push((setup, Error::TooLong));
    for (setup, error) in broken {
        let name = format!("{:?}", setup.steps);
        assert_eq!(budget.create(setup).unwrap_err(), error, "{name}");
    }

    let draft = AutomationSetup {
        name: "Draft".into(),
        trigger: None,
        conditions: Vec::new(),
        steps: Vec::new(),
    };
    assert!(budget.create(draft).is_ok());
}

#[test]
fn a_condition_on_a_formula_takes_only_finite_numbers_so_it_is_kept() {
    let mut budget = Budget::new();
    let expenses = budget.expenses.clone();
    let formula = field(&mut budget.workspace, &expenses, "Left", FieldKind::Formula);
    for matches in [
        Match::Is(Cell::Number(f64::NAN)),
        Match::IsNot(Cell::Number(f64::INFINITY)),
        Match::Above(Cell::Number(f64::NEG_INFINITY)),
        Match::Below(Cell::Number(f64::NAN)),
    ] {
        let mut setup = budget.flag_large();
        setup.conditions = vec![Filter {
            field: formula.clone(),
            matches,
        }];
        assert_eq!(budget.create(setup), Err(Error::WrongKind));
    }
    let mut setup = budget.flag_large();
    setup.conditions = vec![Filter {
        field: formula,
        matches: Match::Above(Cell::Number(100.0)),
    }];
    let kept = budget.create(setup).unwrap();
    let stored = budget.workspace.automations().unwrap();
    assert!(stored.iter().any(|automation| automation.id == kept));
}

#[test]
fn deleting_a_table_takes_its_own_automations_and_turns_off_those_that_use_it() {
    let mut budget = Budget::new();
    let flag = budget.create(budget.flag_large()).unwrap();
    let summary = setup(
        "Monthly summary",
        Trigger::Clicked(budget.months.clone(), budget.summarize.clone()),
        vec![Step::AddRow {
            table: budget.expenses.clone(),
            cells: Vec::new(),
        }],
    );
    let summary = budget.create(summary).unwrap();

    let deleted = budget
        .edit(Mutation::DeleteTable {
            block: budget.expenses.clone(),
        })
        .unwrap();
    assert!(deleted.changed.contains(&Changed::Automations));
    let left = budget.workspace.automations().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, summary);
    assert!(!left[0].on);
    assert_eq!(
        left[0].attention,
        Some(Attention::TableDeleted {
            name: "Expenses".into()
        })
    );
    assert!(!left.iter().any(|automation| automation.id == flag));
    assert!(left[0].setup.steps.is_empty());
    budget
        .edit(Mutation::SetAutomationOn {
            automation: summary,
            on: true,
        })
        .unwrap();
    assert!(budget.workspace.automations().unwrap()[0].on);
}

#[test]
fn removing_a_field_an_automation_uses_turns_it_off() {
    let mut budget = Budget::new();
    budget.create(budget.flag_large()).unwrap();
    budget
        .edit(Mutation::RemoveField {
            block: budget.expenses.clone(),
            field: budget.category.clone(),
        })
        .unwrap();
    let automation = budget.workspace.automations().unwrap().remove(0);
    assert!(!automation.on);
    assert_eq!(
        automation.attention,
        Some(Attention::FieldRemoved {
            table: "Expenses".into(),
            field: "Category".into(),
        })
    );
    assert_eq!(
        automation.setup.steps,
        [notify(&format!("Large expense: {{{}}}", budget.item))]
    );
    let rent = budget.expense();
    assert!(
        budget
            .set(&rent, &budget.amount.clone(), Cell::Number(950.0))
            .ran
            .is_empty()
    );
    budget
        .edit(Mutation::SetAutomationOn {
            automation: automation.id.clone(),
            on: true,
        })
        .unwrap();
    let repaired = budget.workspace.automations().unwrap().remove(0);
    assert!(repaired.on);
    assert_eq!(repaired.attention, None);
}

#[test]
fn an_automation_whose_trigger_field_went_is_repaired_by_choosing_another() {
    let mut budget = Budget::new();
    let mut setup = budget.flag_large();
    setup
        .steps
        .push(notify(&format!("{{{}}} spent", budget.amount)));
    let flag = budget.create(setup).unwrap();
    budget
        .edit(Mutation::RemoveField {
            block: budget.expenses.clone(),
            field: budget.amount.clone(),
        })
        .unwrap();
    let broken = budget.workspace.automations().unwrap().remove(0);
    assert!(broken.setup.conditions.is_empty());
    assert_eq!(broken.setup.steps.last(), Some(&notify("{Amount} spent")));
    let on = Mutation::SetAutomationOn {
        automation: flag.clone(),
        on: true,
    };
    assert_eq!(budget.edit(on.clone()).unwrap_err(), Error::NotAllowed);
    let mut repaired = broken.setup;
    repaired.trigger = Some(Trigger::FieldChanged(
        budget.expenses.clone(),
        budget.item.clone(),
    ));
    budget
        .edit(Mutation::SetAutomation {
            automation: flag,
            setup: Box::new(repaired),
        })
        .unwrap();
    budget.edit(on).unwrap();
    assert!(budget.workspace.automations().unwrap()[0].on);
}

#[test]
fn no_one_writes_as_an_automation_from_outside() {
    let mut budget = Budget::new();
    let flag = budget.create(budget.flag_large()).unwrap();
    let forged = budget.workspace.apply(Request {
        actor: Actor::Automation(flag),
        origin: Origin::Automation,
        mutation: Mutation::AddRow {
            block: budget.expenses.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    });
    assert_eq!(forged.unwrap_err(), Error::NotAllowed);
}

#[test]
fn conditions_compare_numbers_and_dates_and_rule_out_values() {
    let mut budget = Budget::new();
    let expenses = budget.expenses.clone();
    let due = field(&mut budget.workspace, &expenses, "Due", FieldKind::Date);
    let (amount, category) = (budget.amount.clone(), budget.category.clone());
    let setup = AutomationSetup {
        conditions: vec![
            Filter {
                field: due.clone(),
                matches: Match::Below(Cell::Date("2026-11-01".into())),
            },
            Filter {
                field: amount.clone(),
                matches: Match::Below(Cell::Number(100.0)),
            },
            Filter {
                field: category.clone(),
                matches: Match::IsNot(Cell::Select(budget.review.clone())),
            },
        ],
        ..setup(
            "Early and small",
            Trigger::FieldChanged(expenses.clone(), due.clone()),
            vec![notify(&format!("{{{amount}}} is due on {{{due}}}"))],
        )
    };
    budget.create(setup).unwrap();
    let row = budget.expense();
    let due_on = |budget: &mut Budget, date: &str| {
        budget
            .edit(Mutation::SetCell {
                block: expenses.clone(),
                row: row.clone(),
                field: due.clone(),
                value: Cell::Date(date.into()),
            })
            .unwrap()
            .ran
    };
    assert!(due_on(&mut budget, "2026-10-01").is_empty());
    budget.set(&row, &amount, Cell::Number(42.5));
    assert!(due_on(&mut budget, "2026-12-01").is_empty());
    assert_eq!(
        due_on(&mut budget, "2026-10-02")[0].notices,
        ["42.5 is due on 2026-10-02"]
    );
    budget.set(&row, &category, Cell::Select(budget.review.clone()));
    assert!(due_on(&mut budget, "2026-10-03").is_empty());
}

#[test]
fn a_deleted_trigger_table_takes_its_uses_along_so_choosing_another_repairs() {
    let mut budget = Budget::new();
    let (expenses, months) = (budget.expenses.clone(), budget.months.clone());
    let mirror = AutomationSetup {
        conditions: vec![Filter {
            field: budget.amount.clone(),
            matches: Match::NotEmpty,
        }],
        ..setup(
            "Mirror",
            Trigger::RowAdded(expenses.clone()),
            vec![
                Step::AddRow {
                    table: expenses.clone(),
                    cells: Vec::new(),
                },
                Step::AddRow {
                    table: months.clone(),
                    cells: Vec::new(),
                },
                Step::Set {
                    field: budget.category.clone(),
                    value: Cell::Empty,
                },
                notify(&format!("{{{}}} added", budget.item)),
            ],
        )
    };
    let mirror = budget.create(mirror).unwrap();
    budget
        .edit(Mutation::DeleteTable {
            block: expenses.clone(),
        })
        .unwrap();
    let broken = budget.workspace.automations().unwrap().remove(0);
    assert!(broken.setup.conditions.is_empty());
    assert_eq!(
        broken.setup.steps,
        [
            Step::AddRow {
                table: months.clone(),
                cells: Vec::new(),
            },
            notify("{Name} added"),
        ]
    );
    let mut repaired = broken.setup;
    repaired.trigger = Some(Trigger::RowAdded(months));
    budget
        .edit(Mutation::SetAutomation {
            automation: mirror.clone(),
            setup: Box::new(repaired),
        })
        .unwrap();
    budget
        .edit(Mutation::SetAutomationOn {
            automation: mirror,
            on: true,
        })
        .unwrap();
}

#[test]
fn removing_a_select_option_clears_its_cells_and_turns_off_the_automations_that_use_it() {
    let mut budget = Budget::new();
    let flag = budget.create(budget.flag_large()).unwrap();
    let (expenses, category, review) = (
        budget.expenses.clone(),
        budget.category.clone(),
        budget.review.clone(),
    );
    let early = AutomationSetup {
        conditions: vec![Filter {
            field: category.clone(),
            matches: Match::Is(Cell::Select(review.clone())),
        }],
        ..setup(
            "Reviewed",
            Trigger::FieldChanged(expenses.clone(), budget.amount.clone()),
            vec![notify("Reviewed")],
        )
    };
    let reviewed_id = budget.create(early).unwrap();
    let rent = budget.expense();
    budget.set(&rent, &category, Cell::Select(review.clone()));

    budget
        .edit(Mutation::RemoveOption {
            block: expenses.clone(),
            field: category.clone(),
            option: review.clone(),
        })
        .unwrap();
    assert_eq!(budget.cell(&rent, &category), Cell::Empty);
    let automations = budget.workspace.automations().unwrap();
    assert_eq!(automations.len(), 2);
    assert!(automations.iter().all(|automation| !automation.on));
    let flagged = automations
        .iter()
        .find(|automation| automation.id == flag)
        .unwrap();
    assert_eq!(
        flagged.attention,
        Some(Attention::OptionRemoved {
            table: "Expenses".into(),
            field: "Category".into(),
            option: "Review".into(),
        })
    );
    assert_eq!(
        flagged.setup.steps,
        [notify(&format!("Large expense: {{{}}}", budget.item))]
    );
    let reviewed = automations
        .iter()
        .find(|automation| automation.id == reviewed_id)
        .unwrap();
    assert!(reviewed.setup.conditions.is_empty());
    budget
        .edit(Mutation::SetAutomationOn {
            automation: flag,
            on: true,
        })
        .unwrap();
}

#[test]
fn only_a_select_field_removes_an_option_and_the_option_must_exist() {
    let mut budget = Budget::new();
    let (expenses, amount, review) = (
        budget.expenses.clone(),
        budget.amount.clone(),
        budget.review.clone(),
    );
    let wrong_field = Mutation::RemoveOption {
        block: expenses.clone(),
        field: amount,
        option: review.clone(),
    };
    assert_eq!(budget.edit(wrong_field).unwrap_err(), Error::WrongKind);
    let unknown = OptionId::parse(&"0".repeat(32)).unwrap();
    let missing = Mutation::RemoveOption {
        block: expenses,
        field: budget.category.clone(),
        option: unknown,
    };
    assert_eq!(budget.edit(missing).unwrap_err(), Error::NotFound);
}

#[test]
fn a_condition_compares_a_formula_field_by_the_value_it_shows() {
    let mut budget = Budget::new();
    let expenses = budget.expenses.clone();
    let (item, amount) = (budget.item.clone(), budget.amount.clone());
    let double = field(
        &mut budget.workspace,
        &expenses,
        "Double",
        FieldKind::Formula,
    );
    budget
        .edit(Mutation::SetFieldFormula {
            block: expenses.clone(),
            field: double.clone(),
            formula: format!("{{{amount}}} * 2"),
        })
        .unwrap();
    let big = AutomationSetup {
        conditions: vec![Filter {
            field: double.clone(),
            matches: Match::Above(Cell::Number(100.0)),
        }],
        ..setup(
            "Doubled over a hundred",
            Trigger::FieldChanged(expenses.clone(), amount.clone()),
            vec![notify(&format!("{{{item}}} doubles to {{{double}}}"))],
        )
    };
    budget.create(big).unwrap();
    let rent = budget.expense();
    budget.set(&rent, &item, Cell::Text("Rent".into()));

    assert!(
        budget
            .set(&rent, &amount, Cell::Number(40.0))
            .ran
            .is_empty()
    );
    let ran = budget.set(&rent, &amount, Cell::Number(60.0)).ran;
    assert_eq!(ran.len(), 1);
    assert_eq!(ran[0].notices, ["Rent doubles to 120"]);
}

#[test]
fn an_added_row_takes_values_or_the_triggering_rows_fields() {
    let mut budget = Budget::new();
    let (expenses, months) = (budget.expenses.clone(), budget.months.clone());
    let (item, amount, category) = (
        budget.item.clone(),
        budget.amount.clone(),
        budget.category.clone(),
    );
    let month_name = budget.month_name.clone();
    let spent = field(&mut budget.workspace, &months, "Spent", FieldKind::Number);
    let log = |cells: Vec<(FieldId, CellInput)>| {
        setup(
            "Log expense",
            Trigger::FieldChanged(expenses.clone(), amount.clone()),
            vec![Step::AddRow {
                table: months.clone(),
                cells,
            }],
        )
    };
    assert_eq!(
        budget
            .create(log(vec![(
                month_name.clone(),
                CellInput::Trigger(category.clone())
            )]))
            .unwrap_err(),
        Error::WrongKind
    );
    assert_eq!(
        budget
            .create(log(vec![(
                month_name.clone(),
                CellInput::Trigger(amount.clone())
            )]))
            .unwrap_err(),
        Error::WrongKind
    );
    budget
        .create(log(vec![
            (month_name.clone(), CellInput::Trigger(item.clone())),
            (spent.clone(), CellInput::Trigger(amount.clone())),
        ]))
        .unwrap();

    let rent = budget.expense();
    budget.set(&rent, &item, Cell::Text("Rent".into()));
    assert_eq!(budget.set(&rent, &amount, Cell::Number(950.0)).ran.len(), 1);
    let added = budget.workspace.rows(&months, &all()).unwrap().rows;
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].cell(&month_name), Some(&Cell::Text("Rent".into())));
    assert_eq!(added[0].cell(&spent), Some(&Cell::Number(950.0)));
}

#[test]
fn removing_the_field_an_added_row_copies_from_turns_the_automation_off() {
    let mut budget = Budget::new();
    let (expenses, months) = (budget.expenses.clone(), budget.months.clone());
    let (item, month_name) = (budget.item.clone(), budget.month_name.clone());
    let copy = setup(
        "Copy name",
        Trigger::RowAdded(expenses.clone()),
        vec![Step::AddRow {
            table: months.clone(),
            cells: vec![(month_name.clone(), CellInput::Trigger(item.clone()))],
        }],
    );
    budget.create(copy).unwrap();
    budget
        .edit(Mutation::RemoveField {
            block: expenses,
            field: item,
        })
        .unwrap();
    let automation = budget.workspace.automations().unwrap().remove(0);
    assert!(!automation.on);
    assert_eq!(
        automation.attention,
        Some(Attention::FieldRemoved {
            table: "Expenses".into(),
            field: "Name".into(),
        })
    );
    assert_eq!(
        automation.setup.steps,
        [Step::AddRow {
            table: months,
            cells: Vec::new(),
        }]
    );
}

#[test]
fn a_step_creates_a_page_from_a_template_titled_by_a_row_field_as_its_role() {
    let mut budget = Budget::new();
    let expenses = budget.expenses.clone();
    let (item, amount) = (budget.item.clone(), budget.amount.clone());
    let area = budget.workspace.areas().unwrap().remove(0).id;
    let template = page(&mut budget.workspace, &area, "Monthly template");
    let titled = setup(
        "New month page",
        Trigger::FieldChanged(expenses.clone(), item.clone()),
        vec![Step::CreatePage {
            template: template.clone(),
            area: area.clone(),
            parent: None,
            title: Some(item.clone()),
        }],
    );
    let titled = budget.create(titled).unwrap();
    let untitled = setup(
        "Copy template",
        Trigger::FieldChanged(expenses.clone(), amount.clone()),
        vec![Step::CreatePage {
            template: template.clone(),
            area: area.clone(),
            parent: None,
            title: None,
        }],
    );
    budget.create(untitled).unwrap();

    let rent = budget.expense();
    let named = budget.set(&rent, &item, Cell::Text("Rent".into()));
    assert_eq!(named.ran.len(), 1);
    assert!(named.ran[0].outcome.is_ok());
    assert!(named.ran[0].changed.contains(&Changed::Pages(area.clone())));
    let pages = |budget: &mut Budget| {
        budget
            .workspace
            .pages(&area)
            .unwrap()
            .into_iter()
            .filter(|page| page.id != template)
            .map(|page| page.title)
            .collect::<Vec<_>>()
    };
    assert_eq!(pages(&mut budget), ["Rent"]);
    let copied = budget.set(&rent, &amount, Cell::Number(12.0));
    assert!(copied.ran[0].outcome.is_ok());
    assert_eq!(pages(&mut budget), ["Rent", "Monthly template"]);
    let last = budget
        .workspace
        .automations()
        .unwrap()
        .into_iter()
        .find(|automation| automation.id == titled)
        .unwrap()
        .last
        .unwrap();
    assert_eq!(last.pages, 1);

    budget
        .edit(Mutation::SetAutomationRole {
            automation: titled.clone(),
            role: Template::CanView.id(),
        })
        .unwrap();
    let refused = budget.set(&rent, &item, Cell::Text("Water".into()));
    assert_eq!(
        refused.ran[0].outcome,
        Err(Error::Denied {
            capability: Capability::Apply,
            table: "Private".into(),
        })
    );
    assert_eq!(pages(&mut budget), ["Rent", "Monthly template"]);
}

#[test]
fn a_create_page_step_names_a_template_a_parent_in_its_area_and_a_text_field() {
    let mut budget = Budget::new();
    let expenses = budget.expenses.clone();
    let (item, amount) = (budget.item.clone(), budget.amount.clone());
    let area = budget.workspace.areas().unwrap().remove(0).id;
    let template = page(&mut budget.workspace, &area, "Monthly template");
    let work = common::area(&mut budget.workspace, "Work");
    let elsewhere = page(&mut budget.workspace, &work, "Elsewhere");
    let create = |parent: Option<PageId>, title: Option<FieldId>| {
        setup(
            "Create",
            Trigger::FieldChanged(expenses.clone(), item.clone()),
            vec![Step::CreatePage {
                template: template.clone(),
                area: area.clone(),
                parent,
                title,
            }],
        )
    };
    assert_eq!(
        budget.create(create(Some(elsewhere), None)).unwrap_err(),
        Error::NotFound
    );
    assert_eq!(
        budget
            .create(create(None, Some(amount.clone())))
            .unwrap_err(),
        Error::WrongKind
    );
    let missing = PageId::parse(&"0".repeat(32)).unwrap();
    let no_template = AutomationSetup {
        steps: vec![Step::CreatePage {
            template: missing,
            area: area.clone(),
            parent: None,
            title: None,
        }],
        ..create(None, None)
    };
    assert_eq!(budget.create(no_template).unwrap_err(), Error::NotFound);
    assert!(budget.create(create(None, Some(item.clone()))).is_ok());
}

#[test]
fn a_notification_names_the_rows_a_link_field_holds() {
    let mut workspace = workspace();
    let area = area(&mut workspace, "Private");
    let page = page(&mut workspace, &area, "Trips");
    let (people, _) = table(&mut workspace, &page, "People");
    let (trips, _) = table(&mut workspace, &page, "Trips");
    let name = workspace.database(&people).unwrap().unwrap().fields[0]
        .id
        .clone();
    let ana = row(&mut workspace, &people);
    set_cell(
        &mut workspace,
        &people,
        &ana,
        &name,
        Cell::Text("Ana".into()),
    );
    let ben = row(&mut workspace, &people);
    set_cell(
        &mut workspace,
        &people,
        &ben,
        &name,
        Cell::Text("Ben".into()),
    );
    let host = field(&mut workspace, &trips, "Hosts", FieldKind::Link);
    apply(
        &mut workspace,
        Mutation::SetFieldLink {
            block: trips.clone(),
            field: host.clone(),
            table: Some(people.clone()),
        },
    )
    .unwrap();
    let trip = row(&mut workspace, &trips);
    let arrived = setup(
        "Arrived",
        Trigger::FieldChanged(trips.clone(), host.clone()),
        vec![notify(&format!("Hosts: {{{host}}}"))],
    );
    apply(
        &mut workspace,
        Mutation::CreateAutomation {
            setup: Box::new(arrived),
        },
    )
    .unwrap();
    let applied = apply(
        &mut workspace,
        Mutation::SetCell {
            block: trips.clone(),
            row: trip.clone(),
            field: host.clone(),
            value: Cell::Links(vec![ana.clone(), ben.clone()]),
        },
    )
    .unwrap();
    assert_eq!(applied.ran[0].notices, ["Hosts: Ana, Ben"]);
}

#[test]
fn deleting_a_template_page_turns_off_the_automations_that_create_pages_from_it() {
    let mut budget = Budget::new();
    let expenses = budget.expenses.clone();
    let area = budget.workspace.areas().unwrap().remove(0).id;
    let template = page(&mut budget.workspace, &area, "Monthly template");
    let make = budget
        .create(setup(
            "New month page",
            Trigger::RowAdded(expenses.clone()),
            vec![Step::CreatePage {
                template: template.clone(),
                area: area.clone(),
                parent: None,
                title: None,
            }],
        ))
        .unwrap();

    let deleted = budget
        .edit(Mutation::DeletePage {
            page: template.clone(),
        })
        .unwrap();
    assert!(deleted.changed.contains(&Changed::Automations));
    let left = budget.workspace.automations().unwrap();
    assert_eq!(left[0].id, make);
    assert!(!left[0].on);
    assert_eq!(
        left[0].attention,
        Some(Attention::TemplateDeleted {
            name: "Monthly template".into()
        })
    );
}

#[test]
fn reverting_a_deleted_template_restores_the_automations_as_they_were() {
    let mut budget = Budget::new();
    let expenses = budget.expenses.clone();
    let area = budget.workspace.areas().unwrap().remove(0).id;
    let template = page(&mut budget.workspace, &area, "Monthly template");
    budget
        .create(setup(
            "New month page",
            Trigger::RowAdded(expenses.clone()),
            vec![Step::CreatePage {
                template: template.clone(),
                area: area.clone(),
                parent: None,
                title: None,
            }],
        ))
        .unwrap();
    let before = budget.workspace.automations().unwrap();

    let deleted = budget
        .edit(Mutation::DeletePage { page: template })
        .unwrap();
    assert!(!budget.workspace.automations().unwrap()[0].on);

    budget
        .workspace
        .revert(&owner(), std::slice::from_ref(&deleted.action))
        .unwrap();
    assert_eq!(budget.workspace.automations().unwrap(), before);
}

#[test]
fn a_formula_field_reports_the_last_value_it_produced_that_is_not_blank() {
    let mut budget = Budget::new();
    let expenses = budget.expenses.clone();
    let amount = budget.amount.clone();
    let double = field(
        &mut budget.workspace,
        &expenses,
        "Double",
        FieldKind::Formula,
    );
    let label = field(
        &mut budget.workspace,
        &expenses,
        "Label",
        FieldKind::Formula,
    );
    let large = field(
        &mut budget.workspace,
        &expenses,
        "Large",
        FieldKind::Formula,
    );
    for (field, formula) in [
        (&double, format!("{{{amount}}} * 2")),
        (&label, format!("IF({{{amount}}} > 100, \"big\", \"\")")),
        (&large, format!("{{{amount}}} > 100")),
    ] {
        budget
            .edit(Mutation::SetFieldFormula {
                block: expenses.clone(),
                field: field.clone(),
                formula,
            })
            .unwrap();
    }
    for value in [50.0, 300.0, 20.0] {
        let row = budget.expense();
        budget.set(&row, &amount, Cell::Number(value));
    }
    let last = budget.workspace.formula_last_values(&expenses).unwrap();
    assert_eq!(
        last,
        [
            (double, Value::Number(40.0)),
            (label, Value::Text("big".into())),
            (large, Value::Bool(false)),
        ]
    );
}

const EDIT: Allows = Allows {
    read: true,
    propose: false,
    apply: true,
    approve: false,
    manage: false,
};

fn writer(budget: &mut Budget, grants: Vec<Grant>) -> RoleId {
    let setup = RoleSetup {
        name: "Page writer".into(),
        grants,
        sensitive: Sensitive::ALL.into(),
    };
    match budget.edit(Mutation::CreateRole { setup }).unwrap().created {
        Some(Created::Role(role)) => role,
        other => panic!("a Role, got {other:?}"),
    }
}

fn new_month_as(budget: &mut Budget, role: RoleId, template: PageId, area: AreaId) -> Applied {
    let (expenses, item) = (budget.expenses.clone(), budget.item.clone());
    let automation = budget
        .create(setup(
            "New month page",
            Trigger::FieldChanged(expenses, item.clone()),
            vec![Step::CreatePage {
                template,
                area,
                parent: None,
                title: None,
            }],
        ))
        .unwrap();
    budget
        .edit(Mutation::SetAutomationRole { automation, role })
        .unwrap();
    let rent = budget.expense();
    budget.set(&rent, &item, Cell::Text("Rent".into()))
}

#[test]
fn a_create_page_step_needs_read_on_its_template_s_area() {
    let mut budget = Budget::new();
    let private = budget.workspace.areas().unwrap().remove(0).id;
    let shared = area(&mut budget.workspace, "Shared");
    let template = page(&mut budget.workspace, &shared, "Monthly template");
    let role = writer(
        &mut budget,
        vec![Grant {
            target: Target::Area(private.clone()),
            allows: EDIT,
        }],
    );

    let run = new_month_as(&mut budget, role, template, private.clone());
    assert_eq!(
        run.ran[0].outcome,
        Err(Error::Denied {
            capability: Capability::Read,
            table: "Shared".into(),
        })
    );
    assert!(budget.workspace.pages(&private).unwrap().is_empty());
}

#[test]
fn a_create_page_step_needs_apply_on_every_table_its_template_shows() {
    let mut budget = Budget::new();
    let private = budget.workspace.areas().unwrap().remove(0).id;
    let template = page(&mut budget.workspace, &private, "Monthly template");
    let months = budget.months.clone();
    budget
        .edit(Mutation::AddTableView {
            page: template.clone(),
            after: None,
            table: months.clone(),
            title: "Months".into(),
            tabs: Vec::new(),
        })
        .unwrap();
    budget
        .edit(Mutation::ProtectTable {
            table: months,
            roles: vec![Template::CanEdit.id()],
        })
        .unwrap();
    let role = writer(
        &mut budget,
        vec![Grant {
            target: Target::Area(private.clone()),
            allows: EDIT,
        }],
    );

    let run = new_month_as(&mut budget, role, template, private.clone());
    assert_eq!(
        run.ran[0].outcome,
        Err(Error::Denied {
            capability: Capability::Apply,
            table: "Months".into(),
        })
    );
    assert_eq!(budget.workspace.pages(&private).unwrap().len(), 1);
}

#[test]
fn a_notification_hides_the_names_of_a_link_target_its_role_cannot_read() {
    let mut workspace = workspace();
    let private = area(&mut workspace, "Private");
    let work = area(&mut workspace, "Work");
    let page = page(&mut workspace, &private, "Trips");
    let Created::Table(people) = created(
        &mut workspace,
        Mutation::CreateTable {
            area: work.clone(),
            name: "People".into(),
        },
    ) else {
        panic!("a Table")
    };
    let (trips, _) = table(&mut workspace, &page, "Trips");
    let name = workspace.database(&people).unwrap().unwrap().fields[0]
        .id
        .clone();
    let ana = row(&mut workspace, &people);
    set_cell(
        &mut workspace,
        &people,
        &ana,
        &name,
        Cell::Text("Ana".into()),
    );
    let host = field(&mut workspace, &trips, "Hosts", FieldKind::Link);
    apply(
        &mut workspace,
        Mutation::SetFieldLink {
            block: trips.clone(),
            field: host.clone(),
            table: Some(people.clone()),
        },
    )
    .unwrap();
    let trip = row(&mut workspace, &trips);
    let Created::Role(reader) = created(
        &mut workspace,
        Mutation::CreateRole {
            setup: RoleSetup {
                name: "Trip writer".into(),
                grants: vec![Grant {
                    target: Target::Area(private.clone()),
                    allows: EDIT,
                }],
                sensitive: Sensitive::ALL.into(),
            },
        },
    ) else {
        panic!("a Role")
    };
    let Created::Automation(arrived) = created(
        &mut workspace,
        Mutation::CreateAutomation {
            setup: Box::new(setup(
                "Arrived",
                Trigger::FieldChanged(trips.clone(), host.clone()),
                vec![notify(&format!("Hosts: {{{host}}}"))],
            )),
        },
    ) else {
        panic!("an Automation")
    };
    apply(
        &mut workspace,
        Mutation::SetAutomationRole {
            automation: arrived,
            role: reader,
        },
    )
    .unwrap();
    let applied = apply(
        &mut workspace,
        Mutation::SetCell {
            block: trips.clone(),
            row: trip.clone(),
            field: host.clone(),
            value: Cell::Links(vec![ana.clone()]),
        },
    )
    .unwrap();
    assert_eq!(applied.ran[0].notices, ["Hosts: hidden"]);
}
