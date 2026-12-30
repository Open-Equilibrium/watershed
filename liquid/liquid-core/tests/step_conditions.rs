use crate::common;

use common::*;
use liquid_core::{
    ActionId, Allows, AreaId, Assign, Assignee, Attention, AutomationId, AutomationSetup,
    AutomationStep, BlockId,
    Cell::{self, *},
    CellChange, CellInput, ChangeRows, Created, Entry, Error, FieldId, FieldKind as Kind, Filter,
    Grant, MAX_CONDITIONS,
    Match::{self, Above, AllOf, AnyOf, Below, Between, Contains, Is, IsNot, NoneOf, NotEmpty},
    ModelPick,
    Mutation::{self, *},
    NewThread, OptionId, Origin, Purge, Ran, Request, RowId,
    Step::{self, Notify, Set},
    Target, Template, ThreadPermissions, Trigger,
};

struct Desk {
    w: Workspace,
    area: AreaId,
    table: BlockId,
    name: FieldId,
    priority: FieldId,
    high: OptionId,
    low: OptionId,
    points: FieldId,
    button: FieldId,
    row: RowId,
    automation: Option<AutomationId>,
}

fn only_if(act: Step, field: &FieldId, matches: Match) -> AutomationStep {
    let field = field.clone();
    AutomationStep {
        act,
        only_if: vec![Filter { field, matches }],
    }
}

fn notify(message: &str) -> Step {
    let message = message.into();
    Notify { message }
}

fn refusal(error: &Error) -> &str {
    let Error::Refused(text) = error else {
        panic!("a reason, not {error:?}")
    };
    text
}

impl Desk {
    fn new() -> Self {
        let mut w = workspace();
        let area = area(&mut w, "Support");
        let table = table_in_area(&mut w, &area, "Tickets");
        let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
        let priority = field(&mut w, &table, "Priority", Kind::Select);
        let high = option(&mut w, &table, &priority, "High");
        let low = option(&mut w, &table, &priority, "Low");
        let points = field(&mut w, &table, "Points", Kind::Number);
        let button = field(&mut w, &table, "Go", Kind::Button);
        let row = row(&mut w, &table);
        set_cell(&mut w, &table, &row, &name, Text("Export breaks".into()));
        Self {
            w,
            area,
            table,
            name,
            priority,
            high,
            low,
            points,
            button,
            row,
            automation: None,
        }
    }

    fn is(&self, option: &OptionId) -> Match {
        Is(Select(option.clone()))
    }

    fn rank(&self, option: &OptionId) -> Step {
        Set {
            field: self.priority.clone(),
            value: Select(option.clone()),
        }
    }

    fn setup(&self, steps: Vec<AutomationStep>) -> AutomationSetup {
        AutomationSetup {
            name: "Triage".into(),
            trigger: Some(Trigger::Clicked(self.table.clone(), self.button.clone())),
            conditions: Vec::new(),
            steps,
            outside: false,
        }
    }

    fn save(&mut self, steps: Vec<AutomationStep>) -> Result<(), Error> {
        let setup = Box::new(self.setup(steps));
        let Some(automation) = self.automation.clone() else {
            let made = apply(&mut self.w, CreateAutomation { setup })?.created;
            let Some(Created::Automation(id)) = made else {
                panic!("an Automation")
            };
            self.automation = Some(id);
            return Ok(());
        };
        apply(&mut self.w, SetAutomation { automation, setup }).map(drop)
    }

    fn on(&mut self) {
        let automation = self.automation.clone().unwrap();
        apply(
            &mut self.w,
            SetAutomationOn {
                automation,
                on: true,
            },
        )
        .unwrap();
    }

    fn press(&mut self) -> Ran {
        let ran = self.w.press(&owner(), &self.table, &self.row, &self.button);
        ran.unwrap().remove(0)
    }

    fn runs(&mut self, steps: Vec<AutomationStep>) -> Ran {
        self.save(steps).unwrap();
        self.press()
    }

    fn set(&mut self, field: &FieldId, value: Cell) {
        let row = self.row.clone();
        set_cell(&mut self.w, &self.table, &row, field, value);
    }

    fn cell(&mut self, field: &FieldId) -> Cell {
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        let row = rows.into_iter().find(|row| row.id == self.row).unwrap();
        row.cell(field).cloned().unwrap_or(Empty)
    }

    fn latest(&mut self) -> Entry {
        entries(&mut self.w).remove(0)
    }

    fn skipped(&mut self) -> Vec<(usize, String, String)> {
        let skipped = self.latest().skipped.into_iter();
        skipped
            .map(|skip| (skip.step, skip.what, skip.reason))
            .collect()
    }

    fn stops(&mut self, ran: Ran, reason: &str) {
        assert_eq!(refusal(&ran.outcome.unwrap_err()), reason);
        assert!(ran.notices.is_empty());
        let entry = self.latest();
        let told = (entry.title.as_str(), entry.stopped.as_deref());
        assert_eq!(told, ("Stopped “Triage”", Some(reason)));
        let kept = self.w.automations().unwrap().remove(0);
        assert_eq!(self.w.stop_reason(&kept).unwrap().as_deref(), Some(reason));
        assert_eq!(kept.last.unwrap().set, 0);
    }

    fn top(&mut self, field: &FieldId, matches: Match, steps: Vec<AutomationStep>) {
        let field = field.clone();
        let setup = Box::new(AutomationSetup {
            conditions: vec![Filter { field, matches }],
            ..self.setup(steps)
        });
        let automation = self.automation.clone().unwrap();
        apply(&mut self.w, SetAutomation { automation, setup }).unwrap();
    }

    fn added(&mut self, mutation: Mutation) -> (Created, ActionId) {
        let applied = apply(&mut self.w, mutation).unwrap();
        (applied.created.unwrap(), applied.action)
    }

    fn salary(&mut self) -> FieldId {
        let private = area(&mut self.w, "Private");
        let pay = table_in_area(&mut self.w, &private, "Pay");
        let amount = field(&mut self.w, &pay, "Amount", Kind::Number);
        let paid = row(&mut self.w, &pay);
        set_cell(&mut self.w, &pay, &paid, &amount, Number(9000.));
        let salary = field(&mut self.w, &self.table, "Salary", Kind::Formula);
        let formula = SetFieldFormula {
            block: self.table.clone(),
            field: salary.clone(),
            formula: format!("SUM({{{pay}.{amount}}})"),
        };
        apply(&mut self.w, formula).unwrap();
        salary
    }

    fn only_here(&mut self) -> liquid_core::RoleId {
        let here = Grant {
            target: Target::Area(self.area.clone()),
            allows: EDIT,
        };
        role(&mut self.w, vec![here], vec![])
    }

    fn assign(&self) -> Step {
        Step::Assign(Box::new(Assign {
            host: "desk".into(),
            host_name: "This Mac".into(),
            to: Assignee::Thread(Box::new(NewThread {
                root: "/code/acme-api".into(),
                project: "acme-api".into(),
                model: ModelPick {
                    instance: "claude".into(),
                    model: "opus".into(),
                    options: Vec::new(),
                    toggles: Vec::new(),
                },
                permissions: ThreadPermissions::Supervised,
                access: None,
                ask_access: false,
                together: false,
            })),
            task: "Fix it.".into(),
            field: None,
        }))
    }
}

#[test]
fn each_step_sees_the_row_as_the_steps_before_it_left_it() {
    let mut d = Desk::new();
    let double = field(&mut d.w, &d.table, "Double", Kind::Formula);
    let formula = SetFieldFormula {
        block: d.table.clone(),
        field: double.clone(),
        formula: format!("{{{}}} * 2", d.points),
    };
    apply(&mut d.w, formula).unwrap();
    d.set(&d.points.clone(), Number(1.));
    let log = table_in_area(&mut d.w, &d.area, "Log");
    let logged = field(&mut d.w, &log, "Points", Kind::Number);
    let (is_high, is_low) = (d.is(&d.high), d.is(&d.low));
    let score = Set {
        field: d.points.clone(),
        value: Number(60.),
    };
    let copy = Step::AddRow {
        table: log.clone(),
        cells: vec![(logged.clone(), CellInput::Trigger(d.points.clone()))],
    };
    let ran = d.runs(vec![
        d.rank(&d.high).into(),
        only_if(notify("A customer is waiting"), &d.priority, is_high),
        only_if(notify("No hurry"), &d.priority, is_low),
        score.into(),
        only_if(notify("Large"), &double, Above(Number(100.))),
        copy.into(),
    ]);
    ran.outcome.unwrap();
    assert_eq!(ran.notices, ["A customer is waiting", "Large"]);
    let rows = d.w.rows(&log, &all()).unwrap().rows;
    assert_eq!(rows[0].cell(&logged), Some(&Number(60.)));
    let last = d.w.automations().unwrap().remove(0).last.unwrap();
    assert_eq!((last.notified, last.skipped), (2, 1));
    let (what, why) = ("show a notification", "only if “Priority” is “Low”");
    assert_eq!(d.latest().title, "Ran “Triage”");
    assert_eq!(d.skipped(), [(3, what.into(), why.into())]);
}

#[test]
fn a_run_that_skips_every_step_still_shows_in_history() {
    let mut d = Desk::new();
    let step = only_if(d.rank(&d.low), &d.points, NotEmpty);
    d.runs(vec![step]).outcome.unwrap();
    assert_eq!(d.cell(&d.priority.clone()), Empty);
    let (what, why) = ("set “Priority”", "only if “Points” is not empty");
    assert_eq!(d.skipped(), [(1, what.into(), why.into())]);

    let ratio = field(&mut d.w, &d.table, "Ratio", Kind::Formula);
    let formula = SetFieldFormula {
        block: d.table.clone(),
        field: ratio.clone(),
        formula: "1 / 0".into(),
    };
    apply(&mut d.w, formula).unwrap();
    let step = only_if(notify("Never"), &ratio, IsNot(Number(1.)));
    assert!(d.runs(vec![step]).notices.is_empty());
    assert_eq!(d.skipped()[0].2, "“Ratio” shows an error");
}

#[test]
fn a_reason_says_the_condition_in_words() {
    let mut d = Desk::new();
    let due = field(&mut d.w, &d.table, "Due", Kind::Date);
    let done = field(&mut d.w, &d.table, "Done", Kind::Checkbox);
    let day = || Date("2026-12-24".into());
    let long = "x".repeat(200);
    for (field, matches, said) in [
        (
            &d.name,
            Contains("urgent".into()),
            "“Name” contains “urgent”",
        ),
        (&d.name, Match::Empty, "“Name” is empty"),
        (&d.points, Below(Number(3.5)), "“Points” is less than “3.5”"),
        (&due, Above(day()), "“Due” is after “2026-12-24”"),
        (&due, Below(day()), "“Due” is before “2026-12-24”"),
        (&done, Is(Checkbox(true)), "“Done” is checked"),
        (&done, IsNot(Checkbox(false)), "“Done” is checked"),
        (
            &d.name,
            IsNot(Text("Export breaks".into())),
            "“Name” is not “Export breaks”",
        ),
        (
            &d.name,
            Is(Text(long)),
            &format!("“Name” is “{}…”", "x".repeat(80)),
        ),
    ]
    .map(|(field, matches, said)| (field.clone(), matches, said.to_owned()))
    {
        d.runs(vec![only_if(notify("Yes"), &field, matches)]);
        assert_eq!(d.skipped()[0].2, format!("only if {said}"));
    }
}

#[test]
fn a_reason_names_several_values_linked_rows_and_an_id() {
    let mut d = Desk::new();
    let labels = AddField {
        block: d.table.clone(),
        place: liquid_core::Place::Last,
        name: "Labels".into(),
        kind: Kind::Select,
    };
    let (Created::Field(labels), _) = d.added(labels) else {
        panic!("a field")
    };
    let several = SetFieldSeveral {
        block: d.table.clone(),
        field: labels.clone(),
        several: true,
        rest: None,
    };
    apply(&mut d.w, several).unwrap();
    let export = option(&mut d.w, &d.table, &labels, "Export");
    let safari = option(&mut d.w, &d.table, &labels, "Safari");
    let both = Options(vec![export.clone(), safari]);
    let epic = field(&mut d.w, &d.table, "Epic", Kind::Link);
    let link = SetFieldLink {
        block: d.table.clone(),
        field: epic.clone(),
        table: Some(d.table.clone()),
    };
    apply(&mut d.w, link).unwrap();
    let id = give_ids(&mut d.w, &d.table, "REQ");
    let row = d.row.clone();
    for (field, matches, said) in [
        (
            &labels,
            AnyOf(both.clone()),
            "“Labels” contains any of “Export, Safari”",
        ),
        (
            &labels,
            AllOf(both.clone()),
            "“Labels” contains all of “Export, Safari”",
        ),
        (
            &epic,
            AnyOf(Links(vec![row])),
            "“Epic” contains any of the chosen row",
        ),
        (
            &id,
            Above(Text("REQ-7".into())),
            "“ID” is more than “REQ-7”",
        ),
    ] {
        d.runs(vec![only_if(notify("Yes"), field, matches)]);
        assert_eq!(d.skipped()[0].2, format!("only if {said}"));
    }
    d.set(&labels, Options(vec![export]));
    let change = Step::Change {
        field: labels.clone(),
        add: Empty,
        remove: both.clone(),
    };
    d.runs(vec![only_if(change, &labels, NoneOf(both))]);
    let (_, what, reason) = d.skipped().remove(0);
    assert_eq!(what, "change “Labels”");
    assert_eq!(reason, "only if “Labels” contains none of “Export, Safari”");
}

#[test]
fn a_condition_stays_while_one_of_its_options_is_left_and_stops_the_run_without_any() {
    let mut d = Desk::new();
    let labels = field(&mut d.w, &d.table, "Labels", Kind::Select);
    let several = SetFieldSeveral {
        block: d.table.clone(),
        field: labels.clone(),
        several: true,
        rest: None,
    };
    apply(&mut d.w, several).unwrap();
    let mut option = |name: &str| {
        let add = AddOption {
            block: d.table.clone(),
            field: labels.clone(),
            name: name.into(),
            color: 0,
        };
        match d.added(add) {
            (Created::Option(option), action) => (option, action),
            (other, _) => panic!("an option, not {other:?}"),
        }
    };
    let ((export, first), (safari, second)) = (option("Export"), option("Safari"));
    let step = only_if(
        notify("Yes"),
        &labels,
        NoneOf(Options(vec![export, safari])),
    );
    d.save(vec![step]).unwrap();
    d.w.revert(&owner(), &[second]).unwrap();
    assert_eq!(d.press().notices, ["Yes"]);
    d.w.revert(&owner(), &[first]).unwrap();
    let ran = d.press();
    d.stops(
        ran,
        "the condition of step 1 uses an option of “Labels” that was deleted",
    );
}

#[test]
fn a_condition_on_something_deleted_stops_the_whole_run_and_says_so() {
    let mut d = Desk::new();
    let urgent = AddOption {
        block: d.table.clone(),
        field: d.priority.clone(),
        name: "Urgent".into(),
        color: 0,
    };
    let (Created::Option(urgent), option_added) = d.added(urgent) else {
        panic!("an option")
    };
    let extra = AddField {
        block: d.table.clone(),
        place: liquid_core::Place::Last,
        name: "Extra".into(),
        kind: Kind::Text,
    };
    let (Created::Field(extra), field_added) = d.added(extra) else {
        panic!("a field")
    };
    let not_urgent = IsNot(Select(urgent));
    let first = d.rank(&d.high);
    d.save(vec![
        first.clone().into(),
        only_if(notify("Yes"), &d.priority, not_urgent),
    ])
    .unwrap();
    d.w.revert(&owner(), &[option_added]).unwrap();
    let ran = d.press();
    d.stops(
        ran,
        "the condition of step 2 uses an option of “Priority” that was deleted",
    );
    assert_eq!(d.cell(&d.priority.clone()), Empty, "step 1 is taken back");

    d.save(vec![
        first.into(),
        only_if(notify("Yes"), &extra, Match::Empty),
    ])
    .unwrap();
    d.w.revert(&owner(), &[field_added]).unwrap();
    assert_eq!(
        refusal(&d.press().outcome.unwrap_err()),
        "the condition of step 2 uses a field that was deleted"
    );
    assert_eq!(d.cell(&d.priority.clone()), Empty);
}

#[test]
fn a_condition_on_a_linked_row_that_is_gone_stops_the_whole_run_and_says_so() {
    let gone = "a row in “Customer” that was deleted or that its Role may not read";
    for (moved, several) in [(false, false), (false, true), (true, false)] {
        for place in ["its condition", "the condition of step 1", "step 1"] {
            let mut d = Desk::new();
            let table = d.table.clone();
            let customers = table_in_area(&mut d.w, &d.area, "Customers");
            let (lost, kept) = (row(&mut d.w, &customers), row(&mut d.w, &customers));
            let customer = field(&mut d.w, &table, "Customer", Kind::Link);
            set_field_link(&mut d.w, &table, &customer, &customers);
            let matches = match several {
                true => NoneOf(Links(vec![kept, lost.clone()])),
                false => NoneOf(Links(vec![lost.clone()])),
            };
            let steps = vec![notify("Yes").into()];
            d.save(steps.clone()).unwrap();
            match place {
                "its condition" => d.top(&customer, matches, steps),
                "step 1" => {
                    let set = CellChange::Set(CellInput::Value(Text("Met".into())));
                    let change = Step::ChangeRows(Box::new(ChangeRows {
                        table,
                        filters: vec![Filter {
                            field: customer,
                            matches,
                        }],
                        cells: vec![(d.name.clone(), set)],
                    }));
                    d.save(vec![change.into(), notify("Yes").into()]).unwrap();
                }
                _ => d
                    .save(vec![only_if(notify("Yes"), &customer, matches)])
                    .unwrap(),
            }
            let role = d.only_here();
            let automation = d.automation.clone().unwrap();
            apply(&mut d.w, SetAutomationRole { automation, role }).unwrap();
            assert_eq!(d.press().notices, ["Yes"]);

            if moved {
                let private = area(&mut d.w, "Private");
                let to = table_in_area(&mut d.w, &private, "Customers");
                let away = MoveRows {
                    from: customers,
                    rows: vec![lost],
                    to,
                    fields: Vec::new(),
                    apart: true,
                };
                apply(&mut d.w, away).unwrap();
            } else {
                remove_row(&mut d.w, &customers, &lost);
            }
            let ran = d.press();
            d.stops(ran, &format!("{place} uses {gone}"));
        }
    }
}

#[test]
fn the_top_condition_on_something_deleted_stops_the_run_and_says_so() {
    let mut d = Desk::new();
    let extra = AddField {
        block: d.table.clone(),
        place: liquid_core::Place::Last,
        name: "Extra".into(),
        kind: Kind::Text,
    };
    let (Created::Field(extra), field_added) = d.added(extra) else {
        panic!("a field")
    };
    let urgent = AddOption {
        block: d.table.clone(),
        field: d.priority.clone(),
        name: "Urgent".into(),
        color: 0,
    };
    let (Created::Option(urgent), option_added) = d.added(urgent) else {
        panic!("an option")
    };
    let steps = vec![d.rank(&d.high).into()];
    d.save(steps.clone()).unwrap();
    d.top(&d.priority.clone(), Is(Select(urgent)), steps.clone());
    d.w.revert(&owner(), &[option_added]).unwrap();
    let ran = d.press();
    let gone = "its condition uses an option of “Priority” that was deleted";
    d.stops(ran, gone);

    d.top(&extra, NotEmpty, steps);
    let unmet = d.w.press(&owner(), &d.table, &d.row, &d.button).unwrap();
    assert!(unmet.is_empty(), "an unmet condition starts nothing");
    d.w.revert(&owner(), &[field_added]).unwrap();
    let gone = "its condition uses a field that was deleted";
    let ran = d.press();
    d.stops(ran, gone);
    let automation = d.automation.clone().unwrap();
    let ran = d.w.test(&owner(), &automation).unwrap();
    d.stops(ran, gone);
    let plan = d.w.test_plan(&automation).unwrap();
    assert_eq!(refusal(&plan.failure.unwrap()), gone);
    assert_eq!(d.cell(&d.priority.clone()), Empty);
}

#[test]
fn the_top_condition_on_a_field_the_role_may_not_read_stops_the_run() {
    let mut d = Desk::new();
    let salary = d.salary();
    let assign = vec![d.assign().into()];
    d.save(assign.clone()).unwrap();
    d.top(&salary, Above(Number(5000.)), assign);
    d.on();
    assert_eq!(d.press().outcome, Ok(None));
    let start = d.w.starts().unwrap().remove(0).id;
    let role = d.only_here();
    let automation = d.automation.clone().unwrap();
    apply(&mut d.w, SetAutomationRole { automation, role }).unwrap();
    let hidden = "its condition uses “Salary”, which its Role may not read";
    let ran = d.press();
    d.stops(ran, hidden);
    d.w.drop_start(&start).unwrap();

    let steps = vec![d.rank(&d.high).into()];
    d.top(&salary, Below(Number(5000.)), steps);
    let ran = d.press();
    d.stops(ran, hidden);
}

#[test]
fn a_step_never_reads_a_deleted_field_as_empty() {
    let mut d = Desk::new();
    let log = table_in_area(&mut d.w, &d.area, "Log");
    let logged = d.w.database(&log).unwrap().unwrap().fields[0].id.clone();
    let extra = AddField {
        block: d.table.clone(),
        place: liquid_core::Place::Last,
        name: "Extra".into(),
        kind: Kind::Text,
    };
    let (Created::Field(extra), added) = d.added(extra) else {
        panic!("a field")
    };
    let copy = Step::AddRow {
        table: log.clone(),
        cells: vec![(logged, CellInput::Trigger(extra.clone()))],
    };
    let named = notify(&format!("About {{{extra}}}"));
    d.save(vec![copy.into()]).unwrap();
    d.w.revert(&owner(), std::slice::from_ref(&added)).unwrap();
    let gone = "step 1 uses a field that was deleted";
    assert_eq!(refusal(&d.press().outcome.unwrap_err()), gone);
    assert!(d.w.rows(&log, &all()).unwrap().rows.is_empty());
    d.w.undo(&owner()).unwrap().unwrap();
    d.save(vec![named.into()]).unwrap();
    d.w.revert(&owner(), &[added]).unwrap();
    assert_eq!(refusal(&d.press().outcome.unwrap_err()), gone);
}

#[test]
fn a_failed_step_ends_the_run_before_the_next_one() {
    let mut d = Desk::new();
    let urgent = AddOption {
        block: d.table.clone(),
        field: d.priority.clone(),
        name: "Urgent".into(),
        color: 0,
    };
    let (Created::Option(urgent), added) = d.added(urgent) else {
        panic!("an option")
    };
    let score = Set {
        field: d.points.clone(),
        value: Number(1.),
    };
    d.save(vec![
        score.into(),
        d.rank(&urgent).into(),
        only_if(notify("Yes"), &d.priority, Match::Empty),
    ])
    .unwrap();
    d.w.revert(&owner(), &[added]).unwrap();
    let ran = d.press();
    assert!(ran.outcome.is_err() && ran.notices.is_empty());
    assert_eq!(d.cell(&d.points.clone()), Empty);
}

#[test]
fn a_step_takes_the_same_conditions_as_the_top() {
    let mut d = Desk::new();
    let missing = OptionId::parse(&"0".repeat(32)).unwrap();
    for (field, matches, error) in [
        (&d.points, Above(Text("x".into())), Error::WrongKind),
        (&d.points, Between("a".into(), "b".into()), Error::WrongKind),
        (&d.button, Match::Empty, Error::WrongKind),
        (&d.priority, Is(Select(missing)), Error::NotFound),
    ]
    .map(|(field, matches, error)| (field.clone(), matches, error))
    {
        let step = only_if(notify("Yes"), &field, matches);
        assert_eq!(d.save(vec![step]), Err(error));
    }
    let mut many = only_if(notify("Yes"), &d.points, Match::Empty);
    many.only_if = vec![many.only_if[0].clone(); MAX_CONDITIONS + 1];
    assert_eq!(d.save(vec![many]), Err(Error::TooMany));
}

#[test]
fn a_removed_option_or_field_leaves_the_condition_and_turns_the_automation_off() {
    let mut d = Desk::new();
    let is_low = d.is(&d.low);
    d.save(vec![
        only_if(notify("Low"), &d.priority, is_low),
        only_if(notify("Scored"), &d.points, NotEmpty),
    ])
    .unwrap();
    let option = RemoveOption {
        block: d.table.clone(),
        field: d.priority.clone(),
        option: d.low.clone(),
    };
    apply(&mut d.w, option).unwrap();
    let kept = d.w.automations().unwrap().remove(0);
    assert!(!kept.on && matches!(kept.attention, Some(Attention::OptionRemoved { .. })));
    let left = |steps: &[AutomationStep]| -> Vec<usize> {
        steps.iter().map(|step| step.only_if.len()).collect()
    };
    assert_eq!(left(&kept.setup.steps), [0, 1]);
    d.on();
    let field = RemoveField {
        block: d.table.clone(),
        field: d.points.clone(),
    };
    apply(&mut d.w, field).unwrap();
    let kept = d.w.automations().unwrap().remove(0);
    assert!(!kept.on && matches!(kept.attention, Some(Attention::FieldRemoved { .. })));
    assert_eq!(left(&kept.setup.steps), [0, 0]);
}

#[test]
fn a_condition_on_a_field_the_role_may_not_read_stops_the_run() {
    let mut d = Desk::new();
    let salary = d.salary();
    let rich = only_if(notify("Yes"), &salary, Above(Number(5000.)));
    d.save(vec![d.rank(&d.high).into(), rich]).unwrap();
    assert_eq!(d.press().notices, ["Yes"]);
    d.set(&d.priority.clone(), Empty);
    let role = d.only_here();
    let automation = d.automation.clone().unwrap();
    apply(&mut d.w, SetAutomationRole { automation, role }).unwrap();
    let ran = d.press();
    let hidden = "the condition of step 2 uses “Salary”, which its Role may not read";
    d.stops(ran, hidden);
    assert_eq!(d.cell(&d.priority.clone()), Empty);
}

#[test]
fn an_agent_cannot_put_a_field_it_may_not_read_into_a_condition() {
    let mut d = Desk::new();
    let salary = d.salary();
    let here = Grant {
        target: Target::Area(d.area.clone()),
        allows: EDIT,
    };
    let whole = Grant {
        target: Target::Workspace,
        allows: Allows {
            apply: true,
            ..Allows::default()
        },
    };
    let scribe = scribe(&mut d.w, Template::CanManage);
    let narrow = role(&mut d.w, vec![whole, here], vec![]);
    set_agent_role(&mut d.w, narrow);
    let mut by_agent = |setup| {
        let mutation = CreateAutomation {
            setup: Box::new(setup),
        };
        d.w.apply(Request {
            actor: scribe.clone(),
            origin: Origin::Cli,
            mutation,
        })
    };
    let rich = || Above(Number(5000.));
    let setup = AutomationSetup {
        name: "Peek".into(),
        trigger: Some(Trigger::RowAdded(d.table.clone())),
        conditions: Vec::new(),
        steps: vec![only_if(notify("Yes"), &d.points, NotEmpty)],
        outside: false,
    };
    by_agent(setup.clone()).unwrap();
    let mut in_step = setup.clone();
    in_step.steps[0].only_if.push(Filter {
        field: salary,
        matches: rich(),
    });
    let at_the_top = AutomationSetup {
        conditions: in_step.steps[0].only_if.clone(),
        ..setup
    };
    for setup in [in_step, at_the_top] {
        assert!(matches!(by_agent(setup), Err(Error::Denied { .. })));
    }
}

#[test]
fn a_test_shows_first_which_steps_would_run() {
    let mut d = Desk::new();
    let (is_high, is_low) = (d.is(&d.high), d.is(&d.low));
    d.save(vec![
        d.rank(&d.high).into(),
        only_if(notify("High"), &d.priority, is_high),
        only_if(notify("Low"), &d.priority, is_low),
    ])
    .unwrap();
    let before = d.latest();
    let automation = d.automation.clone().unwrap();
    let plan = d.w.test_plan(&automation).unwrap();
    assert_eq!(plan.title, "Export breaks");
    assert_eq!(plan.failure, None);
    let steps: Vec<_> = plan
        .steps
        .iter()
        .map(|step| (step.what.as_str(), step.skipped.as_deref()))
        .collect();
    let low = Some("only if “Priority” is “Low”");
    assert_eq!(
        steps,
        [
            ("set “Priority”", None),
            ("show a notification", None),
            ("show a notification", low)
        ]
    );
    assert_eq!(d.latest(), before);
    assert_eq!(d.cell(&d.priority.clone()), Empty, "nothing is written");

    let ran = d.w.test(&owner(), &automation).unwrap();
    assert_eq!(ran.notices, ["High"]);

    let salary = d.salary();
    d.save(vec![only_if(notify("Yes"), &salary, NotEmpty)])
        .unwrap();
    let role = d.only_here();
    let change = SetAutomationRole {
        automation: automation.clone(),
        role,
    };
    apply(&mut d.w, change).unwrap();
    let plan = d.w.test_plan(&automation).unwrap();
    assert!(refusal(&plan.failure.unwrap()).contains("may not read"));
}

#[test]
fn an_agent_starts_only_when_its_step_runs() {
    let mut d = Desk::new();
    let score = Set {
        field: d.points.clone(),
        value: Number(3.),
    };
    let is_high = d.is(&d.high);
    let hand_over = only_if(d.assign(), &d.priority, is_high);
    d.save(vec![score.into(), hand_over]).unwrap();
    d.on();
    d.press().outcome.unwrap().unwrap();
    assert!(d.w.starts().unwrap().is_empty());
    assert_eq!(
        d.cell(&d.points.clone()),
        Number(3.),
        "the rest runs at once"
    );
    let (what, why) = ("assign to a new thread", "only if “Priority” is “High”");
    assert_eq!(d.skipped(), [(2, what.into(), why.into())]);

    d.set(&d.points.clone(), Empty);
    d.set(&d.priority.clone(), Select(d.high.clone()));
    assert_eq!(d.press().outcome, Ok(None));
    let start = d.w.starts().unwrap().remove(0).id;
    let order = d.w.start_order(&start, None).unwrap().unwrap();
    assert_eq!(order.stale, None);
    assert!(
        order.message.contains("\"Points\": \"3\"\n"),
        "{}",
        order.message
    );
    assert_eq!(d.cell(&d.points.clone()), Empty, "until the host took it");

    d.set(&d.priority.clone(), Select(d.low.clone()));
    let order = d.w.start_order(&start, None).unwrap().unwrap();
    let stale = "“assign to a new thread” runs only if “Priority” is “High”";
    assert_eq!(order.stale.as_deref(), Some(stale));
    d.set(&d.priority.clone(), Select(d.high.clone()));

    d.w.confirm_starts(std::slice::from_ref(&start), &[])
        .unwrap();
    assert!(d.w.send_start(&start, "t1", None).unwrap());
    d.set(&d.priority.clone(), Select(d.low.clone()));
    let ran = d.w.accept_start(&start, None, None).unwrap().unwrap();
    ran.outcome.unwrap().unwrap();
    assert!(d.skipped().is_empty(), "the agent already has the row");
    assert_eq!(d.cell(&d.points.clone()), Number(3.));
    let shown = d.w.row_of_thread("desk", "t1").unwrap().unwrap();
    assert_eq!(shown.row, d.row);
}

#[test]
fn a_step_runs_only_when_every_one_of_its_conditions_is_met() {
    let mut d = Desk::new();
    let mut both = only_if(notify("Yes"), &d.priority, d.is(&d.high));
    both.only_if.push(Filter {
        field: d.points.clone(),
        matches: Above(Number(5.)),
    });
    d.save(vec![both]).unwrap();
    let (priority, points) = (d.priority.clone(), d.points.clone());
    let (high, low) = (Select(d.high.clone()), Select(d.low.clone()));
    for (rank, score, unmet) in [
        (&high, 9., None),
        (&low, 8., Some("only if “Priority” is “High”")),
        (&high, 1., Some("only if “Points” is more than “5”")),
    ] {
        d.set(&priority, rank.clone());
        d.set(&points, Number(score));
        let ran = d.press();
        ran.outcome.unwrap();
        assert_eq!(ran.notices.len(), usize::from(unmet.is_none()));
        let reasons: Vec<_> = d.skipped().into_iter().map(|skip| skip.2).collect();
        assert_eq!(reasons, Vec::from_iter(unmet));
    }
}

#[test]
fn a_test_keeps_the_reasons_it_knows_when_a_later_step_stops() {
    let mut d = Desk::new();
    let salary = d.salary();
    d.save(vec![
        only_if(notify("Low"), &d.priority, d.is(&d.low)),
        only_if(notify("Rich"), &salary, NotEmpty),
    ])
    .unwrap();
    let role = d.only_here();
    let automation = d.automation.clone().unwrap();
    let change = SetAutomationRole {
        automation: automation.clone(),
        role,
    };
    apply(&mut d.w, change).unwrap();
    let plan = d.w.test_plan(&automation).unwrap();
    let why = "the condition of step 2 uses “Salary”, which its Role may not read";
    assert_eq!(refusal(&plan.failure.unwrap()), why);
    let skipped: Vec<_> = plan.steps.iter().map(|s| s.skipped.as_deref()).collect();
    assert_eq!(skipped, [Some("only if “Priority” is “Low”"), None]);
}

#[test]
fn a_condition_compares_the_number_a_formula_shows() {
    let mut d = Desk::new();
    let more = field(&mut d.w, &d.table, "More", Kind::Formula);
    let formula = SetFieldFormula {
        block: d.table.clone(),
        field: more.clone(),
        formula: format!("{{{}}} + 0.1", d.points),
    };
    apply(&mut d.w, formula).unwrap();
    d.set(&d.points.clone(), Number(0.2));
    let ran = d.runs(vec![
        only_if(notify("Same"), &more, Is(Number(0.3))),
        only_if(notify("More"), &more, Above(Number(0.3))),
    ]);
    assert_eq!(ran.notices, ["Same"]);
}

#[test]
fn a_waiting_start_says_that_its_formula_shows_an_error() {
    let mut d = Desk::new();
    let ratio = field(&mut d.w, &d.table, "Ratio", Kind::Formula);
    let formula = SetFieldFormula {
        block: d.table.clone(),
        field: ratio.clone(),
        formula: format!("1 / {{{}}}", d.points),
    };
    apply(&mut d.w, formula).unwrap();
    d.set(&d.points.clone(), Number(1.));
    d.save(vec![only_if(d.assign(), &ratio, Is(Number(1.)))])
        .unwrap();
    d.on();
    assert_eq!(d.press().outcome, Ok(None));
    let start = d.w.starts().unwrap().remove(0).id;
    d.set(&d.points.clone(), Number(0.));
    let order = d.w.start_order(&start, None).unwrap().unwrap();
    let stale = "“assign to a new thread” was skipped: “Ratio” shows an error";
    assert_eq!(order.stale.as_deref(), Some(stale));
}

#[test]
fn delete_for_good_leaves_no_name_of_the_table_a_skipped_step_adds_to() {
    let mut d = Desk::new();
    let payroll = table_in_area(&mut d.w, &d.area, "Payroll");
    let add = Step::AddRow {
        table: payroll.clone(),
        cells: Vec::new(),
    };
    d.runs(vec![only_if(add, &d.points, NotEmpty)]);
    assert_eq!(d.skipped()[0].1, "add a row to “Payroll”");
    let run = d.latest().actions;
    let block = payroll.clone();
    apply(&mut d.w, DeleteTable { block }).unwrap();
    d.w.purge(&owner(), &Purge::Table(payroll)).unwrap();
    let kept = d.w.history(None, 200).unwrap();
    assert!(!serde_json::to_string(&kept).unwrap().contains("Payroll"));
    let entry = entries(&mut d.w).into_iter().find(|e| e.actions == run);
    let skipped = entry.unwrap().skipped.remove(0);
    assert_eq!(skipped.what, "add a row to a deleted Table");
}

#[test]
fn a_changed_condition_ends_the_consent_to_start_agents() {
    let mut d = Desk::new();
    let is_high = d.is(&d.high);
    d.save(vec![only_if(d.assign(), &d.priority, is_high)])
        .unwrap();
    d.on();
    let scribe = scribe(&mut d.w, Template::CanManage);
    let mut setup = d.w.automations().unwrap().remove(0).setup;
    setup.steps[0].only_if.clear();
    let mutation = SetAutomation {
        automation: d.automation.clone().unwrap(),
        setup: Box::new(setup),
    };
    let request = Request {
        actor: scribe.clone(),
        origin: Origin::Cli,
        mutation,
    };
    let Some(Created::Proposal(held)) = d.w.apply(request).unwrap().created else {
        panic!("a Proposal")
    };
    let all = liquid_core::Permission::Owner;
    d.w.approve(&owner(), &all, &held).unwrap();
    assert!(!d.w.automations().unwrap()[0].on);

    let is_low = d.is(&d.low);
    let mut setup = d.w.automations().unwrap().remove(0).setup;
    setup.steps[0].only_if.push(Filter {
        field: d.priority.clone(),
        matches: is_low,
    });
    let request = Request {
        actor: scribe.clone(),
        origin: Origin::Cli,
        mutation: SetAutomation {
            automation: d.automation.clone().unwrap(),
            setup: Box::new(setup),
        },
    };
    d.w.apply(request).unwrap();
    let described = d.w.proposals().unwrap().remove(0).description;
    assert!(
        described.contains("only if “Priority” is “Low”"),
        "{described}"
    );
    let narrow = role(&mut d.w, Vec::new(), Vec::new());
    allow_role(&mut d.w, narrow);
    let told = told_in_proposals(&mut d.w, &scribe);
    assert!(
        told.ends_with(". It uses something deleted or hidden"),
        "{told}"
    );
}

#[test]
fn delete_for_good_takes_the_reasons_of_skipped_steps_along() {
    let mut d = Desk::new();
    let name = Is(Text("Mia Berg".into()));
    d.runs(vec![only_if(notify("Yes"), &d.name, name)]);
    assert!(d.skipped()[0].2.contains("Mia Berg"));
    let table = d.table.clone();
    apply(
        &mut d.w,
        DeleteTable {
            block: table.clone(),
        },
    )
    .unwrap();
    d.w.purge(&owner(), &Purge::Table(table)).unwrap();
    let kept = d.w.history(None, 200).unwrap();
    let kept = serde_json::to_string(&kept).unwrap();
    assert!(!kept.contains("Mia Berg"));
    assert!(
        entries(&mut d.w)
            .iter()
            .any(|entry| entry.title == "Ran an Automation")
    );
}

#[test]
fn delete_for_good_takes_the_reason_of_a_stopped_run_along() {
    let mut d = Desk::new();
    let salary = d.salary();
    let rich = only_if(notify("Yes"), &salary, Above(Number(5000.)));
    d.save(vec![rich]).unwrap();
    let role = d.only_here();
    let automation = d.automation.clone().unwrap();
    apply(&mut d.w, SetAutomationRole { automation, role }).unwrap();
    d.press().outcome.unwrap_err();
    let block = d.table.clone();
    apply(&mut d.w, DeleteTable { block }).unwrap();
    d.w.purge(&owner(), &Purge::Table(d.table.clone())).unwrap();
    let kept = d.w.history(None, 200).unwrap();
    assert!(!serde_json::to_string(&kept).unwrap().contains("Salary"));
    let kept = entries(&mut d.w);
    let stopped = kept.iter().find(|entry| entry.stopped.is_some()).unwrap();
    assert_eq!(stopped.title, "Stopped an Automation");
}

#[test]
fn a_broken_step_after_the_agent_is_told_before_it_starts() {
    let mut d = Desk::new();
    let salary = d.salary();
    let rich = only_if(d.rank(&d.high), &salary, Above(Number(5000.)));
    d.save(vec![d.assign().into(), rich]).unwrap();
    d.on();
    assert_eq!(d.press().outcome, Ok(None));
    let start = d.w.starts().unwrap().remove(0).id;
    let role = d.only_here();
    let automation = d.automation.clone().unwrap();
    let change = SetAutomationRole {
        automation: automation.clone(),
        role,
    };
    apply(&mut d.w, change).unwrap();
    d.w.drop_start(&start).unwrap();
    let hidden = "the condition of step 2 uses “Salary”, which its Role may not read";
    let plan = d.w.test_plan(&automation).unwrap();
    assert_eq!(refusal(&plan.failure.unwrap()), hidden);
    let ran = d.press();
    d.stops(ran, hidden);
    let ran = d.w.test(&owner(), &automation).unwrap();
    d.stops(ran, hidden);
    assert!(d.w.starts().unwrap().is_empty(), "no agent is asked for");
}

#[test]
fn a_waiting_start_is_not_sent_when_a_later_step_broke() {
    let mut d = Desk::new();
    let extra = AddField {
        block: d.table.clone(),
        place: liquid_core::Place::Last,
        name: "Extra".into(),
        kind: Kind::Text,
    };
    let (Created::Field(extra), added) = d.added(extra) else {
        panic!("a field")
    };
    let named = notify(&format!("About {{{extra}}}"));
    d.save(vec![d.assign().into(), named.into()]).unwrap();
    d.on();
    assert_eq!(d.press().outcome, Ok(None));
    let start = d.w.starts().unwrap().remove(0).id;
    assert_eq!(d.w.start_order(&start, None).unwrap().unwrap().stale, None);
    d.w.revert(&owner(), &[added]).unwrap();
    let order = d.w.start_order(&start, None).unwrap().unwrap();
    let gone = "step 2 uses a field that was deleted";
    assert_eq!(order.stale.as_deref(), Some(gone));
}

#[test]
fn a_waiting_start_whose_condition_broke_is_not_sent() {
    let mut d = Desk::new();
    let extra = AddField {
        block: d.table.clone(),
        place: liquid_core::Place::Last,
        name: "Extra".into(),
        kind: Kind::Text,
    };
    let (Created::Field(extra), added) = d.added(extra) else {
        panic!("a field")
    };
    let score = Set {
        field: d.points.clone(),
        value: Number(3.),
    };
    d.save(vec![d.assign().into()]).unwrap();
    let late = only_if(notify("Yes"), &extra, Match::Empty);
    d.top(
        &extra,
        Match::Empty,
        vec![score.into(), d.assign().into(), late],
    );
    d.on();
    assert_eq!(d.press().outcome, Ok(None));
    let start = d.w.starts().unwrap().remove(0).id;
    assert_eq!(d.w.start_order(&start, None).unwrap().unwrap().stale, None);
    d.w.confirm_starts(std::slice::from_ref(&start), &[])
        .unwrap();
    assert!(d.w.send_start(&start, "t1", None).unwrap());
    d.w.revert(&owner(), &[added]).unwrap();
    let order = d.w.start_order(&start, None).unwrap().unwrap();
    let gone = "its condition uses a field that was deleted";
    assert_eq!(order.stale.as_deref(), Some(gone));

    let ran = d.w.accept_start(&start, None, None).unwrap().unwrap();
    d.stops(ran, gone);
    assert_eq!(d.cell(&d.points.clone()), Empty);
    let shown = d.w.row_of_thread("desk", "t1").unwrap().unwrap();
    assert_eq!(shown.row, d.row, "the agent keeps the row it has");
}
