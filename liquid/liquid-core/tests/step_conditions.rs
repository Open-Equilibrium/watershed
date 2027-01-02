use crate::common;

use common::*;
use liquid_core::{
    ActionId, Allows, AreaId, Attention, AutomationId, AutomationSetup, AutomationStep, BlockId,
    Cell::{self, *},
    CellChange, CellInput, ChangeRows, ChartSetup, ChartSource, ChartValue, Created, Entry, Error,
    FieldId, FieldKind as Kind, Filter, Grant,
    Match::{self, Above, AllOf, AnyOf, Below, Between, Contains, Is, IsNot, NoneOf, NotEmpty},
    Mutation::{self, *},
    OptionId, Origin, PageId, Permission, Purge, Ran, ReadNumber, Request, RowId, RowQuery,
    Step::{self, Set},
    Target, Template, Trigger, told, typed_number,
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
        let (table, name) = titled_table(&mut w, &area, "Tickets");
        let priority = field(&mut w, &table, "Priority", Kind::Select);
        let high = option(&mut w, &table, &priority, "High");
        let low = option(&mut w, &table, &priority, "Low");
        let points = field(&mut w, &table, "Points", Kind::Number);
        let button = field(&mut w, &table, "Go", Kind::Button);
        let row = filled_row(&mut w, &table, &name, Text("Export breaks".into()));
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
        let clicked = Trigger::Clicked(self.table.clone(), self.button.clone());
        *rule("Triage", clicked, steps)
    }

    fn save(&mut self, steps: Vec<AutomationStep>) -> Result<(), Error> {
        let setup = Box::new(self.setup(steps));
        let Some(automation) = self.automation.clone() else {
            let made = apply(&mut self.w, CreateAutomation { setup })?.created;
            let id = id_of!(Automation, made.unwrap());
            self.automation = Some(id);
            return Ok(());
        };
        apply(&mut self.w, SetAutomation { automation, setup }).map(drop)
    }

    fn on(&mut self) {
        let automation = self.automation.clone().unwrap();
        apply(&mut self.w, switch_on(&automation)).unwrap();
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
            .map(|skip| (skip.step, skip.what, told(&skip.reason)))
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

    fn extra(&mut self) -> (FieldId, ActionId) {
        let (made, added) = self.added(new_field(&self.table, "Extra", Kind::Text));
        (id_of!(Field, made), added)
    }

    fn urgent(&mut self) -> (OptionId, ActionId) {
        let (made, added) = self.added(AddOption {
            block: self.table.clone(),
            field: self.priority.clone(),
            name: "Urgent".into(),
            color: 0,
        });
        (id_of!(Option, made), added)
    }

    fn salary(&mut self) -> FieldId {
        let private = area(&mut self.w, "Private");
        let pay = table_in_area(&mut self.w, &private, "Pay");
        let amount = field(&mut self.w, &pay, "Amount", Kind::Number);
        filled_row(&mut self.w, &pay, &amount, Number(9000.));
        let salary = field(&mut self.w, &self.table, "Salary", Kind::Formula);
        let formula = formula_change(&self.table, &salary, &format!("SUM({{{pay}.{amount}}})"));
        apply(&mut self.w, formula).unwrap();
        salary
    }

    fn only_here(&mut self) -> liquid_core::RoleId {
        let here = grant(Target::Area(self.area.clone()), EDIT);
        role(&mut self.w, vec![here], vec![])
    }

    fn assign(&self) -> Step {
        common::assign("This Mac", "Fix it.")
    }
}

#[test]
fn each_step_sees_the_row_as_the_steps_before_it_left_it() {
    let mut d = Desk::new();
    let double = field(&mut d.w, &d.table, "Double", Kind::Formula);
    let formula = formula_change(&d.table, &double, &format!("{{{}}} * 2", d.points));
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
    assert_eq!((last.notified, last.skipped, last.set), (2, 1, 1));
    let (what, why) = ("show a notification", "only if “Priority” is “Low”");
    assert_eq!(d.latest().title, "Ran “Triage”");
    assert_eq!(d.skipped(), [(3, what.into(), why.into())]);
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

    let rich = only_if(d.rank(&d.high), &salary, Above(Number(5000.)));
    d.top(&d.name.clone(), NotEmpty, vec![d.assign().into(), rich]);
    let ran = d.press();
    let later = "the condition of step 2 uses “Salary”, which its Role may not read";
    d.stops(ran, later);
}

#[test]
fn one_change_stops_each_broken_automation_once_and_undo_removes_the_rows() {
    let mut d = Desk::new();
    let (extra, added) = d.extra();
    for top in [true, false] {
        let step = only_if(notify("Yes"), &extra, Match::Empty);
        let mut setup = rule("Triage", Trigger::RowAdded(d.table.clone()), vec![step]);
        if top {
            setup.conditions = std::mem::take(&mut setup.steps[0].only_if);
        }
        automate(&mut d.w, setup);
    }
    d.w.revert(&owner(), &[added]).unwrap();
    let add = AddRows {
        block: d.table.clone(),
        rows: vec![vec![], vec![]],
    };
    let stopped = |w: &mut Workspace| entries(w).iter().filter(|e| e.stopped.is_some()).count();
    let applied = apply(&mut d.w, add).unwrap();
    assert_eq!(stopped(&mut d.w), 2);
    assert_eq!(applied.ran.len(), 2);
    d.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(d.w.rows(&d.table, &all()).unwrap().rows.len(), 1);
}

#[test]
fn a_step_never_reads_a_deleted_field_as_empty() {
    let mut d = Desk::new();
    let (log, logged) = titled_table(&mut d.w, &d.area, "Log");
    let (extra, added) = d.extra();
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
    let (urgent, added) = d.urgent();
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
    apply(&mut d.w, remove_field(&d.table, &d.points)).unwrap();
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
    let block = d.table.clone();
    apply(&mut d.w, DeleteTable { block }).unwrap();
    d.w.purge(&owner(), &Purge::Table(d.table.clone())).unwrap();
    let kept = entries(&mut d.w);
    let stopped = |entry: &Entry| entry.title == "Stopped an Automation";
    assert!(kept.iter().any(stopped));
}

#[test]
fn approval_needs_the_agent_to_still_read_the_automation() {
    let mut d = Desk::new();
    let salary = d.salary();
    let agent = scribe(&mut d.w, Template::CanManage);
    let step = only_if(notify("Yes"), &salary, NotEmpty);
    let setup = Box::new(d.setup(vec![step]));
    apply_as(&mut d.w, &agent, CreateAutomation { setup }).unwrap();
    let proposal = d.w.proposals().unwrap().remove(0).id;
    let allow = |w: &mut Workspace| w.approve(&owner(), &Permission::Owner, &proposal);
    let narrow = d.only_here();
    set_agent_role(&mut d.w, narrow);
    let approved = allow(&mut d.w);
    assert!(matches!(approved, Err(Error::Refused(_))));
    assert!(d.w.automations().unwrap().is_empty());
    assert_eq!(d.w.proposals().unwrap()[0].id, proposal);
    let revoke = RevokeAgentGrant {
        host: "desk".into(),
        thread: "t".into(),
    };
    apply(&mut d.w, revoke).unwrap();
    assert!(allow(&mut d.w).is_err());
    set_agent_role(&mut d.w, Template::CanView.id());
    allow(&mut d.w).unwrap();
}

#[test]
fn an_agent_cannot_put_a_field_it_may_not_read_into_a_condition() {
    let mut d = Desk::new();
    let salary = d.salary();
    let here = grant(Target::Area(d.area.clone()), EDIT);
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
        apply_as(&mut d.w, &scribe, mutation)
    };
    let rich = || Above(Number(5000.));
    let steps = vec![only_if(notify("Yes"), &d.points, NotEmpty)];
    let setup = *rule("Peek", Trigger::RowAdded(d.table.clone()), steps);
    by_agent(setup.clone()).unwrap();
    let mut in_step = setup.clone();
    in_step.steps[0].only_if.push(filter(&salary, rich()));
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
        .map(|step| (step.what.as_str(), step.skipped.as_deref().map(told)))
        .collect();
    let low = Some("only if “Priority” is “Low”".to_owned());
    assert_eq!(
        steps,
        [
            ("set “Priority”", None),
            ("show a notification", None),
            ("show a notification", low.clone())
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
    apply(&mut d.w, role_change(&automation, role)).unwrap();
    let plan = d.w.test_plan(&automation).unwrap();
    assert!(refusal(&plan.failure.unwrap()).contains("may not read"));

    let is_low = d.is(&d.low);
    d.save(vec![
        only_if(notify("Low"), &d.priority, is_low),
        only_if(notify("Rich"), &salary, NotEmpty),
    ])
    .unwrap();
    let plan = d.w.test_plan(&automation).unwrap();
    assert_eq!(plan.steps[0].skipped.as_deref().map(told), low);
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
    both.only_if.push(filter(&d.points, Above(Number(5.))));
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
    apply(&mut d.w, table_deletion(&payroll)).unwrap();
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
    let asked = apply_as(&mut d.w, &scribe, mutation).unwrap();
    let held = id_of!(Proposal, asked.created.unwrap());
    let all = liquid_core::Permission::Owner;
    d.w.approve(&owner(), &all, &held).unwrap();
    assert!(!d.w.automations().unwrap()[0].on);

    let is_low = d.is(&d.low);
    let mut setup = d.w.automations().unwrap().remove(0).setup;
    setup.steps[0].only_if.push(filter(&d.priority, is_low));
    let mutation = SetAutomation {
        automation: d.automation.clone().unwrap(),
        setup: Box::new(setup),
    };
    apply_as(&mut d.w, &scribe, mutation).unwrap();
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
    apply(&mut d.w, table_deletion(&table)).unwrap();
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
fn a_waiting_start_whose_condition_broke_is_not_sent() {
    let mut d = Desk::new();
    let (extra, added) = d.extra();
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

impl Desk {
    fn draws(&self, page: &PageId, block: &BlockId, filters: &[Filter]) -> Mutation {
        SetChart {
            page: page.clone(),
            block: block.clone(),
            setup: ChartSetup {
                source: Some(ChartSource::Table(self.table.clone())),
                value: ChartValue::Sum(self.points.clone()),
                filters: filters.to_vec(),
                ..Default::default()
            },
        }
    }

    fn shown(&mut self, field: &FieldId, matches: Match) -> [u32; 2] {
        let rows = self.w.row_ids(&self.table, &all()).unwrap();
        let bits = |met: &[RowId]| {
            let met = |row| met.contains(row);
            let bits = rows.iter().enumerate().filter(|(_, row)| met(*row));
            bits.map(|(at, _)| 1 << at).sum::<u32>()
        };
        let asked = Filter {
            field: field.clone(),
            matches,
        };
        let query = RowQuery {
            filters: vec![asked.clone()],
            ..all()
        };
        let query = self.w.on_page(None, &self.table, query).unwrap();
        let viewed = bits(&self.w.row_ids(&self.table, &query).unwrap());

        let page = page(&mut self.w, &self.area, "Board");
        let block = chart_block(&mut self.w, &page);
        let draws = self.draws(&page, &block, std::slice::from_ref(&asked));
        apply(&mut self.w, draws).unwrap();
        let drawn = self.w.chart(&page, &block).unwrap().unwrap();
        [
            viewed,
            drawn.points.iter().map(|point| point.value as u32).sum(),
        ]
    }

    fn change_where(&self, filter: Filter) -> Step {
        let marked = CellChange::Set(CellInput::Value(Text("Met".into())));
        Step::ChangeRows(Box::new(ChangeRows {
            table: self.table.clone(),
            filters: vec![filter],
            cells: vec![(self.name.clone(), marked)],
        }))
    }

    fn everywhere(&mut self, field: &FieldId, matches: Match) -> [u32; 3] {
        let [viewed, charted] = self.shown(field, matches.clone());
        let filter = Filter {
            field: field.clone(),
            matches,
        };
        let change = self.change_where(filter);
        self.runs(vec![change.into()]).outcome.unwrap();
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        let mut changed = 0;
        for (at, row) in rows.iter().enumerate() {
            if row.cell(&self.name) == Some(&Text("Met".into())) {
                changed |= 1 << at;
                set_cell(&mut self.w, &self.table, &row.id, &self.name, Empty);
            }
        }
        [viewed, charted, changed]
    }
}

#[test]
fn a_condition_finds_the_same_rows_wherever_it_stands() {
    let mut d = Desk::new();
    let table = d.table.clone();
    let (second, third) = (row(&mut d.w, &table), row(&mut d.w, &table));
    for (row, points) in [(&d.row, 1.), (&second, 2.), (&third, 4.)] {
        set_cell(&mut d.w, &table, row, &d.points, Number(points));
    }

    let checked = field(&mut d.w, &table, "Large", Kind::Formula);
    let formula = format!("IF({{{}}} = 2, 1 / 0, {{{}}} = 1)", d.points, d.points);
    set_formula(&mut d.w, &table, &checked, &formula);
    for (matches, met) in [
        (Is(Checkbox(true)), 1),
        (Is(Checkbox(false)), 4),
        (IsNot(Checkbox(true)), 4),
        (Match::Empty, 0),
    ] {
        assert_eq!(
            d.everywhere(&checked, matches.clone()),
            [met; 3],
            "{matches:?}"
        );
    }

    let customers = table_in_area(&mut d.w, &d.area, "Customers");
    let (gone, kept) = (row(&mut d.w, &customers), row(&mut d.w, &customers));
    let customer = field(&mut d.w, &table, "Customer", Kind::Link);
    set_field_link(&mut d.w, &table, &customer, &customers);
    let both = vec![gone.clone(), kept.clone()];
    let first = d.row.clone();
    set_cell(
        &mut d.w,
        &table,
        &first,
        &customer,
        Links(vec![gone.clone()]),
    );
    set_cell(&mut d.w, &table, &second, &customer, Links(both.clone()));
    set_cell(
        &mut d.w,
        &table,
        &third,
        &customer,
        Links(vec![kept.clone()]),
    );
    remove_row(&mut d.w, &customers, &gone);
    for (matches, met) in [(Match::Empty, 1), (NotEmpty, 6), (Is(Links(vec![kept])), 6)] {
        let found = d.everywhere(&customer, matches.clone());
        assert_eq!(found, [met; 3], "{matches:?}");
    }
    for (matches, met) in [
        (Is(Links(vec![gone.clone()])), 0),
        (AnyOf(Links(both.clone())), 6),
        (NoneOf(Links(both.clone())), 1),
        (NoneOf(Links(vec![gone])), 7),
        (AllOf(Links(both)), 0),
    ] {
        let found = d.shown(&customer, matches.clone());
        assert_eq!(found, [met; 2], "{matches:?}");
    }

    let id = give_ids(&mut d.w, &table, "APP");
    for part in ["APP2", "app-2", "2"] {
        let matches = Contains(part.into());
        assert_eq!(d.everywhere(&id, matches), [2; 3], "{part}");
    }
}

#[test]
fn a_condition_that_fits_no_more_never_keeps_another_from_being_removed() {
    let mut d = Desk::new();
    let table = d.table.clone();
    let due = field(&mut d.w, &table, "Due", Kind::Date);
    let done = field(&mut d.w, &table, "Done", Kind::Checkbox);
    let day = Between("2026-12-01".into(), "2026-12-20".into());
    let asked = |field: &FieldId, matches: Match| Filter {
        field: field.clone(),
        matches,
    };
    let both = [asked(&due, day), asked(&done, Is(Checkbox(true)))];
    let page = page(&mut d.w, &d.area, "Board");
    let (_, view) = block(&mut d.w, show_table(&page, &table));
    let tab = d.w.view(&page, &view).unwrap().unwrap().tabs[0].id.clone();
    let block = chart_block(&mut d.w, &page);
    d.save(vec![notify("Met").into()]).unwrap();
    let automation = d.automation.clone().unwrap();
    let keep = |d: &mut Desk, filters: &[Filter]| {
        let views = SetTab {
            target: (page.clone(), view.clone()).into(),
            tab: tab.clone(),
            change: tab_change(|it| it.filters = Some(filters.to_vec())),
        };
        let asks = SetAutomation {
            automation: automation.clone(),
            setup: Box::new(AutomationSetup {
                conditions: filters.to_vec(),
                ..d.setup(vec![notify("Met").into()])
            }),
        };
        for mutation in [views, d.draws(&page, &block, filters), asks] {
            apply(&mut d.w, mutation).unwrap();
        }
    };
    keep(&mut d, &both);
    for field in [&due, &done] {
        let retype = SetFieldKind {
            block: table.clone(),
            field: field.clone(),
            kind: Kind::Text,
            several: false,
        };
        apply(&mut d.w, retype).unwrap();
    }
    keep(&mut d, &both[1..]);
    let switch = SetAutomationOn {
        automation: automation.clone(),
        on: true,
    };
    assert_eq!(apply(&mut d.w, switch).unwrap_err(), Error::NotAllowed);
    keep(&mut d, &[]);
    d.on();
    assert_eq!(d.press().notices, ["Met"]);
}

#[test]
fn a_typed_number_is_read_whole_or_refused() {
    let (us, german) = (['.', ','], [',', '.']);
    let read = |text, symbols| typed_number(text, &["€", "EUR"], symbols, false);
    for (text, symbols, number) in [
        ("400,5", us, 400.5),
        ("1 234", us, 1234.),
        ("12,5%", german, 0.125),
        ("400.5", german, 400.5),
        ("400.5", ['٫', '٬'], 400.5),
        ("1,234", us, 1234.),
        ("1,234", german, 1.234),
        ("1.234.567,89", us, 1234567.89),
        ("1.000", german, 1000.),
        ("1.000", us, 1.),
        ("1,234.50", us, 1234.5),
        ("€-5", us, -5.),
        ("-5 EUR", us, -5.),
        (".5", us, 0.5),
        ("9007199254740992", us, 9_007_199_254_740_992.),
        ("0.00000000001", us, 1e-11),
    ] {
        assert_eq!(read(text, symbols), ReadNumber::Number(number), "{text}");
    }
    for (text, symbols) in [
        ("1.2.3", german),
        ("1,23,4", us),
        ("1€23", us),
        ("€€1", us),
        ("", us),
    ] {
        assert_eq!(read(text, symbols), ReadNumber::Unclear, "{text}");
    }
    for text in ["9007199254740993", "0.12345678901234567890"] {
        assert_eq!(read(text, us), ReadNumber::TooPrecise, "{text}");
    }
    let percent = |text| typed_number(text, &["%"], us, true);
    assert_eq!(percent("0.7%"), ReadNumber::Number(0.007));
    assert_eq!(percent("0.7"), ReadNumber::Number(0.007));
    assert_eq!(percent("12%3"), ReadNumber::Unclear);
}

#[derive(Clone, Copy, Debug)]
enum GoneThing {
    OneOfTwoOptions,
    OneOfTwoRows,
    MovedAway,
}

#[test]
fn a_rule_that_names_something_gone_is_never_evaluated() {
    use GoneThing::*;
    for gone in [OneOfTwoOptions, OneOfTwoRows, MovedAway] {
        for place in ["its condition", "the condition of step 1", "step 1"] {
            let mut d = Desk::new();
            let role = d.only_here();
            let table = d.table.clone();
            let (urgent, added) = d.urgent();
            let customers = table_in_area(&mut d.w, &d.area, "Customers");
            let private = area(&mut d.w, "Private");
            let hidden = table_in_area(&mut d.w, &private, "Customers");
            let (lost, kept) = (row(&mut d.w, &customers), row(&mut d.w, &customers));
            let customer = field(&mut d.w, &table, "Customer", Kind::Link);
            set_field_link(&mut d.w, &table, &customer, &customers);
            let (option, linked) = (d.priority.clone(), customer.clone());
            let (field, matches) = match gone {
                OneOfTwoOptions => (option, NoneOf(Options(vec![urgent, d.low.clone()]))),
                MovedAway => (linked, NoneOf(Links(vec![lost.clone()]))),
                OneOfTwoRows => (linked, NoneOf(Links(vec![lost.clone(), kept]))),
            };
            let filter = Filter { field, matches };
            let mut setup = d.setup(vec![notify("Met").into()]);
            match place {
                "its condition" => setup.conditions.push(filter),
                "step 1" => setup.steps = vec![d.change_where(filter).into()],
                _ => setup.steps[0].only_if.push(filter),
            }
            let plain = d.setup(vec![notify("Plain").into()]);
            let [runs, off, written, proposed] = [&setup, &setup, &plain, &plain].map(|setup| {
                let setup = Box::new(setup.clone());
                let made = d.added(CreateAutomation { setup }).0;
                let Created::Automation(automation) = made else {
                    panic!("an Automation")
                };
                let role = role.clone();
                let named = automation.clone();
                let narrowed = SetAutomationRole { automation, role };
                apply(&mut d.w, narrowed).unwrap();
                named
            });
            let on = |automation: &AutomationId, on| SetAutomationOn {
                automation: automation.clone(),
                on,
            };
            for quiet in [&off, &written, &proposed] {
                apply(&mut d.w, on(quiet, false)).unwrap();
            }
            let set = |automation: &AutomationId| SetAutomation {
                automation: automation.clone(),
                setup: Box::new(setup.clone()),
            };
            let scribe = scribe(&mut d.w, Template::CanManage);
            let asked = Request {
                actor: scribe,
                origin: Origin::Ui,
                mutation: set(&proposed),
            };
            let Some(Created::Proposal(waits)) = d.w.apply(asked).unwrap().created else {
                panic!("a proposal")
            };
            assert!(d.press().outcome.is_ok(), "{gone:?} {place}");

            match gone {
                OneOfTwoOptions => drop(d.w.revert(&owner(), &[added]).unwrap()),
                OneOfTwoRows => drop(remove_row(&mut d.w, &customers, &lost)),
                MovedAway => {
                    let away = MoveRows {
                        from: customers,
                        rows: vec![lost],
                        to: hidden,
                        fields: Vec::new(),
                        apart: true,
                    };
                    apply(&mut d.w, away).unwrap();
                }
            }
            let why = match gone {
                OneOfTwoOptions => "an option of “Priority” that was deleted",
                _ => "a row in “Customer” that was deleted or that its Role may not read",
            };
            let reason = format!("{place} uses {why}");
            let ran = d.press();
            assert!(ran.notices.is_empty());
            assert_eq!(refusal(&ran.outcome.unwrap_err()), reason);
            let kept = d.w.automations().unwrap();
            let kept = kept.iter().find(|kept| kept.id == runs).unwrap();
            assert!(kept.on, "{reason}");
            let switched = apply(&mut d.w, on(&off, true)).unwrap_err();
            assert_eq!(refusal(&switched), reason);
            let refused = apply(&mut d.w, set(&written)).unwrap_err();
            assert_eq!(refused, Error::NotFound, "{reason}");
            let approved = d.w.approve(&owner(), &Permission::Owner, &waits);
            assert!(approved.is_err(), "{reason}");
        }
    }
}

#[test]
fn a_rule_cannot_tell_a_row_moved_out_of_reach_from_a_deleted_one() {
    for deleted in [true, false] {
        let mut d = Desk::new();
        let role = d.only_here();
        let customers = table_in_area(&mut d.w, &d.area, "Customers");
        let private = area(&mut d.w, "Private");
        let hidden = table_in_area(&mut d.w, &private, "Customers");
        let sole = row(&mut d.w, &customers);
        let customer = field(&mut d.w, &d.table, "Customer", Kind::Link);
        set_field_link(&mut d.w, &d.table, &customer, &customers);
        d.set(&customer, Links(vec![sole.clone()]));
        d.save(vec![only_if(notify("Step"), &customer, Match::Empty)])
            .unwrap();
        let step = only_if(notify("Step"), &customer, Match::Empty);
        d.top(&customer, Match::Empty, vec![step]);
        let automation = d.automation.clone().unwrap();
        apply(&mut d.w, SetAutomationRole { automation, role }).unwrap();
        if deleted {
            remove_row(&mut d.w, &customers, &sole);
        } else {
            let away = MoveRows {
                from: customers,
                rows: vec![sole],
                to: hidden,
                fields: Vec::new(),
                apart: true,
            };
            apply(&mut d.w, away).unwrap();
        }
        assert_eq!(d.press().notices, ["Step"], "deleted: {deleted}");
    }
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
    apply(&mut d.w, formula_change(&d.table, &ratio, "1 / 0")).unwrap();
    let step = only_if(notify("Never"), &ratio, IsNot(Number(1.)));
    assert!(d.runs(vec![step]).notices.is_empty());
    assert_eq!(d.skipped()[0].2, "“Ratio” shows an error");
}

#[test]
fn a_waiting_start_is_not_sent_when_a_later_step_broke() {
    let mut d = Desk::new();
    let (extra, added) = d.extra();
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
fn a_saved_chart_stops_filtering_by_a_removed_single_choice() {
    let mut d = Desk::new();
    let (urgent, added) = d.urgent();
    d.set(&d.points.clone(), Number(7.));
    let filters = vec![Filter {
        field: d.priority.clone(),
        matches: Is(Select(urgent)),
    }];
    let page = page(&mut d.w, &d.area, "Board");
    let block = chart_block(&mut d.w, &page);
    let draws = d.draws(&page, &block, &filters);
    apply(&mut d.w, draws).unwrap();
    d.w.revert(&owner(), &[added]).unwrap();
    let drawn = d.w.chart(&page, &block).unwrap().unwrap();
    assert_eq!(
        drawn.points.iter().map(|point| point.value).sum::<f64>(),
        7.
    );
}
