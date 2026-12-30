use liquid_core::{Attention, Dependent};

use super::several_rows::{asks, every};
use super::space::{Space, all_of, cell, every_entry, mutation, number, query, written};
use crate::api::automation::{
    BridgeAssign, BridgeAttention, BridgeAttentionKind, BridgeAutomationSetup, BridgeCellChange,
    BridgeNamedAgent, BridgeNewThread, BridgeStartState, BridgeStep, BridgeStepCell,
    BridgeStepKind, BridgeThreadPlace, BridgeTrigger, BridgeTriggerKind, BridgeWorkspaceAutomation,
};
use crate::api::database::{
    BridgeCell, BridgeCellKind, BridgeFieldKind, BridgeFilter, BridgeLinkedRow, BridgeMatch,
};
use crate::api::session::{BridgeModelChoice, BridgePermissions};
use crate::api::several_rows::BridgeRowsPress;
use crate::api::workspace::{BridgeDependent, BridgeDependentKind, BridgeResourceKind};
use crate::mirror::Mirror;

pub(super) fn step(kind: BridgeStepKind) -> BridgeStep {
    BridgeStep {
        kind,
        field: None,
        value: None,
        remove: None,
        table: None,
        cells: Vec::new(),
        message: None,
        template: None,
        area: None,
        parent: None,
        row: false,
        assign: None,
        only_if: Vec::new(),
        fill: None,
        filters: Vec::new(),
    }
}

pub(super) fn when(
    kind: BridgeTriggerKind,
    table: &str,
    field: Option<&str>,
    steps: Vec<BridgeStep>,
) -> BridgeAutomationSetup {
    BridgeAutomationSetup {
        name: "Flag".into(),
        trigger: Some(BridgeTrigger {
            kind,
            table: table.into(),
            field: field.map(Into::into),
        }),
        conditions: Vec::new(),
        steps,
        outside: false,
    }
}

#[test]
fn an_automation_saved_as_read_keeps_its_linked_rows() {
    let space = Space::new("linked-values");
    let (table, trips) = (space.table("Expenses"), space.table("Trips"));
    let trip = space.field(&table, "Trip", BridgeFieldKind::Link);
    let amount = space.field(&table, "Amount", BridgeFieldKind::Number);
    space.make(mutation!(
        SetFieldLink,
        block = &table,
        field = &trip,
        link = &trips
    ));
    let lisbon = BridgeCell {
        links: vec![BridgeLinkedRow {
            id: space.row(&trips),
            name: String::new(),
            page: false,
            shown_id: None,
            table: None,
            moved: None,
        }],
        ..cell(BridgeCellKind::Links)
    };
    let set = BridgeStep {
        field: Some(trip.clone()),
        value: Some(lisbon.clone()),
        ..step(BridgeStepKind::Set)
    };
    let add = BridgeStep {
        table: Some(table.clone()),
        cells: vec![BridgeStepCell {
            field: trip,
            value: Some(lisbon),
            from: None,
            from_row: false,
            change: BridgeCellChange::Set,
        }],
        ..step(BridgeStepKind::AddRow)
    };
    let setup = when(
        BridgeTriggerKind::FieldChanged,
        &table,
        Some(&amount),
        vec![set, add],
    );
    let create = mutation!(CreateAutomation, automation_setup = setup.clone());
    let automation = space.make(create).automation.unwrap();
    let read = || space.find(query!(Automations)).automations.remove(0).setup;
    space.make(mutation!(
        SetAutomation,
        automation = &automation,
        automation_setup = BridgeAutomationSetup {
            name: "Renamed".into(),
            ..read()
        }
    ));
    let saved = read();
    assert_eq!((saved.name.as_str(), saved.steps), ("Renamed", setup.steps));
}

#[test]
fn an_automation_keeps_its_setup_and_reports_its_runs() {
    let space = Space::new("automation");
    let table = space.table("Expenses");
    let origin = space.field(&table, "Origin", BridgeFieldKind::Link);
    space.make(mutation!(
        SetFieldLink,
        block = &table,
        field = &origin,
        link = &table
    ));
    let amount = space.field(&table, "Amount", BridgeFieldKind::Number);
    let note = space.field(&table, "Note", BridgeFieldKind::Text);
    let flag = space.field(&table, "Flag", BridgeFieldKind::Button);
    let changes = space.hear(1, all_of(BridgeResourceKind::Automations));
    let heard = || changes.lock().unwrap().len();
    let before = heard();
    let template = mutation!(DuplicatePage, page = &space.page, on = true);
    let template = space.make(template);
    let copy = |value, from: Option<&String>| BridgeStepCell {
        field: note.clone(),
        value,
        from: from.cloned(),
        from_row: false,
        change: BridgeCellChange::Set,
    };
    let setup = BridgeAutomationSetup {
        conditions: vec![BridgeFilter {
            field: amount.clone(),
            matches: BridgeMatch::Above,
            value: Some(number(500.0)),
            until: None,
            moving: None,
        }],
        ..when(
            BridgeTriggerKind::FieldChanged,
            &table,
            Some(&amount),
            vec![
                BridgeStep {
                    message: Some(format!("Large: {{{amount}}}")),
                    ..step(BridgeStepKind::Notify)
                },
                BridgeStep {
                    table: Some(table.clone()),
                    cells: vec![
                        copy(Some(written(BridgeCellKind::Text, "copy")), None),
                        BridgeStepCell {
                            field: origin.clone(),
                            value: None,
                            from: None,
                            from_row: true,
                            change: BridgeCellChange::Set,
                        },
                    ],
                    ..step(BridgeStepKind::AddRow)
                },
                BridgeStep {
                    template: template.page.clone(),
                    area: Some(space.area.clone()),
                    ..step(BridgeStepKind::CreatePage)
                },
            ],
        )
    };
    let create = mutation!(CreateAutomation, automation_setup = setup.clone());
    let automation = space.make(create).automation.unwrap();
    assert_eq!(heard(), before + 1);
    let read = || -> Option<BridgeWorkspaceAutomation> {
        space.find(query!(Automations)).automations.pop()
    };
    let listed = read().unwrap();
    assert_eq!((listed.id.as_str(), listed.on), (&*automation, true));
    assert_eq!(listed.setup, setup);
    assert_eq!(listed.owner.as_ref(), Some(&table));
    let row = space.row(&table);
    let ran = space.fill(&table, &row, &amount, number(950.0)).ran;
    assert_eq!((ran.len(), ran[0].failure.as_ref()), (1, None));
    assert_eq!(ran[0].notices, ["Large: 950"]);
    let last = read().unwrap().last.unwrap();
    assert_eq!((last.added, last.pages, last.notified), (1, 1, 1));
    let rows = space.find(query!(Rows, block = &table)).rows;
    let copies: Vec<_> = rows.iter().filter(|copy| copy.id != row).collect();
    assert_eq!(copies.len(), 1);
    let linked = copies[0].cells.iter().find(|cell| cell.field == origin);
    let linked = linked.unwrap().value.links.iter().map(|link| &link.id);
    assert_eq!(linked.collect::<Vec<_>>(), [&row]);

    let set = BridgeStep {
        field: Some(amount.clone()),
        value: Some(number(1.0)),
        ..step(BridgeStepKind::Set)
    };
    let pressed = when(BridgeTriggerKind::Clicked, &table, Some(&flag), vec![set]);
    space.make(mutation!(
        SetAutomation,
        automation = &automation,
        automation_setup = pressed
    ));
    let press = |field: &str| space.press(table.clone(), row.clone(), field.into());
    assert_eq!(press(&flag).unwrap().len(), 1);
    assert!(press(&amount).is_err());
    assert_eq!(space.test(automation.clone()).unwrap().failure, None);
    let version = space.versions(&space.page).remove(0).after;
    let preview = space.preview(space.page.clone(), version).unwrap();
    let read_only = "a version is read-only";
    let refused = preview.press(table.clone(), row.clone(), flag.clone());
    assert_eq!(refused.unwrap_err(), read_only);
    let refused = preview.test(automation.clone());
    assert_eq!(refused.unwrap_err(), read_only);
    space.make(mutation!(SetAutomationOn, automation = &automation));
    assert!(!read().unwrap().on);
    space.make(mutation!(RemoveField, block = &table, field = &flag));
    let attention = read().unwrap().attention.unwrap();
    assert_eq!(attention.kind, BridgeAttentionKind::FieldRemoved);
    let named = (attention.table.as_str(), attention.field.as_deref());
    assert_eq!(named, ("Expenses", Some("Flag")));
    space.make(mutation!(RemoveAutomation, automation = &automation));
    assert!(read().is_none());

    let empty = BridgeStep {
        value: Some(cell(BridgeCellKind::Text)),
        ..step(BridgeStepKind::Set)
    };
    let nameless = when(BridgeTriggerKind::RowAdded, &table, None, vec![empty]);
    let refused = space.apply(mutation!(CreateAutomation, automation_setup = nameless));
    assert_eq!(refused.unwrap_err(), "field is missing or no identity");
}

#[test]
fn a_step_keeps_its_condition_and_says_why_it_was_skipped() {
    let space = Space::new("only-if");
    let table = space.table("Tickets");
    let points = space.field(&table, "Points", BridgeFieldKind::Number);
    let button = space.field(&table, "Check", BridgeFieldKind::Button);
    let only_large = BridgeStep {
        message: Some("Large".into()),
        only_if: vec![BridgeFilter {
            field: points.clone(),
            matches: BridgeMatch::Above,
            value: Some(number(5.0)),
            until: None,
            moving: None,
        }],
        ..step(BridgeStepKind::Notify)
    };
    let set = BridgeStep {
        field: Some(points.clone()),
        value: Some(number(3.0)),
        ..step(BridgeStepKind::Set)
    };
    let setup = when(
        BridgeTriggerKind::Clicked,
        &table,
        Some(&button),
        vec![set, only_large],
    );
    let create = mutation!(CreateAutomation, automation_setup = setup.clone());
    let automation = space.make(create).automation.unwrap();
    let listed = || space.find(query!(Automations)).automations.remove(0);
    assert_eq!(listed().setup, setup);
    let row = space.row(&table);

    let reason = "only if “Points” is more than “5”";
    let plan = space.test_plan(automation.clone()).unwrap();
    let shown: Vec<_> = plan
        .steps
        .iter()
        .map(|step| (step.what.as_str(), step.skipped.as_deref()))
        .collect();
    assert_eq!(
        shown,
        [
            ("set “Points”", None),
            ("show a notification", Some(reason))
        ]
    );
    assert_eq!(plan.failure, None);

    let ran = space
        .press(table.clone(), row.clone(), button.clone())
        .unwrap()
        .remove(0);
    assert_eq!((ran.failure, ran.notices), (None, Vec::new()));
    assert_eq!(listed().last.unwrap().skipped, 1);
    let run = space.history(every_entry()).unwrap().entries.remove(0);
    let skipped = &run.skipped[0];
    assert_eq!(
        (skipped.step, skipped.what.as_str(), skipped.reason.as_str()),
        (2, "show a notification", reason)
    );
    assert_eq!(run.stopped, None);

    let mut enough = setup;
    enough.steps[0].value = Some(number(7.0));
    let change = mutation!(
        SetAutomation,
        automation = &automation,
        automation_setup = enough
    );
    space.make(change);
    let plan = space.test_plan(automation).unwrap();
    assert!(plan.steps.iter().all(|step| step.skipped.is_none()));
    let ran = space.press(table, row, button).unwrap().remove(0);
    assert_eq!((ran.failure, ran.notices), (None, vec!["Large".to_owned()]));
    assert_eq!(listed().last.unwrap().skipped, 0);
    let run = space.history(every_entry()).unwrap().entries.remove(0);
    assert!(run.skipped.is_empty());
}

#[test]
fn a_stopped_run_reaches_history_and_last_run_with_its_reason() {
    let space = Space::new("stopped");
    let table = space.table("Tickets");
    let button = space.field(&table, "Check", BridgeFieldKind::Button);
    let extra = mutation!(
        AddField,
        block = &table,
        last = true,
        text = "Extra",
        field_kind = BridgeFieldKind::Text
    );
    let extra = space.make(extra);
    let notify = BridgeStep {
        message: Some("Yes".into()),
        ..step(BridgeStepKind::Notify)
    };
    let setup = BridgeAutomationSetup {
        conditions: vec![BridgeFilter {
            field: extra.field.unwrap(),
            matches: BridgeMatch::Empty,
            value: None,
            until: None,
            moving: None,
        }],
        ..when(
            BridgeTriggerKind::Clicked,
            &table,
            Some(&button),
            vec![notify],
        )
    };
    space.make(mutation!(CreateAutomation, automation_setup = setup));
    let row = space.row(&table);
    assert!(!space.revert(vec![extra.action]).unwrap().conflict);
    let reason = Some("its condition uses a field that was deleted");
    let ran = space.press(table, row, button).unwrap().remove(0);
    assert_eq!((ran.failure.as_deref(), ran.action), (reason, None));
    let run = space.history(every_entry()).unwrap().entries.remove(0);
    assert_eq!(run.stopped.as_deref(), reason);
    let last = space.find(query!(Automations)).automations.remove(0).last;
    assert_eq!(last.unwrap().stopped.as_deref(), reason);
}

#[test]
fn a_dependent_names_what_would_break_by_its_kind() {
    let name = || "Total".to_owned();
    for (dependent, kind) in [
        (Dependent::Chart(name()), BridgeDependentKind::Chart),
        (
            Dependent::Calculation(name()),
            BridgeDependentKind::Calculation,
        ),
        (Dependent::View(name()), BridgeDependentKind::View),
        (
            Dependent::OwnAutomation(name()),
            BridgeDependentKind::OwnAutomation,
        ),
        (
            Dependent::WorkspaceAutomation(name()),
            BridgeDependentKind::WorkspaceAutomation,
        ),
    ] {
        let shown: BridgeDependent = dependent.mirror();
        assert_eq!(shown, BridgeDependent { kind, name: name() });
    }
}

#[test]
fn an_automation_problem_names_the_lost_table_template_or_option() {
    let shown = |problem: Attention| -> BridgeAttention { problem.mirror() };
    let name = || "Tasks".to_owned();
    let table = shown(Attention::TableDeleted { name: name() });
    assert_eq!(table.kind, BridgeAttentionKind::TableDeleted);
    assert_eq!((table.table, table.page), (name(), None));
    let template = shown(Attention::TemplateDeleted { name: name() });
    assert_eq!(template.kind, BridgeAttentionKind::TemplateDeleted);
    assert_eq!(
        (template.table, template.page),
        (String::new(), Some(name()))
    );
    let option = shown(Attention::OptionRemoved {
        table: name(),
        field: "Status".into(),
        option: "Done".into(),
    });
    assert_eq!(option.kind, BridgeAttentionKind::OptionRemoved);
    assert_eq!(option.field.as_deref(), Some("Status"));
    assert_eq!(option.option.as_deref(), Some("Done"));
    let changed = shown(Attention::FieldChanged {
        table: name(),
        field: "Status".into(),
    });
    assert_eq!(changed.kind, BridgeAttentionKind::FieldChanged);
    assert_eq!(changed.field.as_deref(), Some("Status"));
}

pub(super) fn new_thread(space: &Space) -> BridgeAssign {
    BridgeAssign {
        host: "studio".into(),
        host_name: "studio".into(),
        agent: None,
        thread: Some(BridgeNewThread {
            root: "/work/shop".into(),
            project: "shop".into(),
            model: BridgeModelChoice {
                instance: "codex".into(),
                model: "gpt".into(),
                option_ids: vec!["effort".into()],
                values: vec!["high".into()],
                toggle_ids: vec!["fast".into()],
            },
            permissions: BridgePermissions::Supervised,
            role: Some(liquid_core::Template::CanEdit.id().to_string()),
            area: Some(space.area.clone()),
            ask_access: false,
            together: false,
        }),
        task: "Fix the ticket".into(),
    }
}

#[test]
fn a_row_is_assigned_once_the_host_took_it() {
    let space = Space::new("assign");
    let table = space.table("Tickets");
    let button = space.field(&table, "Assign", BridgeFieldKind::Button);
    let row = space.row(&table);
    let to = new_thread(&space);
    let assign = BridgeStep {
        assign: Some(to.clone()),
        ..step(BridgeStepKind::Assign)
    };
    let setup = when(
        BridgeTriggerKind::Clicked,
        &table,
        Some(&button),
        vec![assign],
    );
    let create = mutation!(CreateAutomation, automation_setup = setup.clone());
    let automation = space.make(create).automation.unwrap();
    let listed = space.find(query!(Automations)).automations.remove(0);
    assert_eq!((listed.on, listed.setup), (false, setup));
    space.make(mutation!(
        SetAutomationOn,
        automation = &automation,
        on = true
    ));
    let starts = space.hear(9, all_of(BridgeResourceKind::Starts));
    let before = starts.lock().unwrap().len();
    space
        .press(table.clone(), row.clone(), button.clone())
        .unwrap();
    assert_eq!(starts.lock().unwrap().len(), before + 1);
    let start = space.starts().unwrap().remove(0);
    assert_eq!(start.row.as_ref().unwrap().row, row);
    assert_eq!((&start.thread, &start.refused), (&None, &None));
    assert_eq!(space.accept_mention(start.id.clone()), Ok(false));
    let order = space.start_order(start.id.clone(), None).unwrap().unwrap();
    assert_eq!((order.stale, order.previous), (None, None));
    assert!(order.message.ends_with("Task\nFix the ticket"));
    space
        .confirm_starts(vec![start.id.clone(), "gone".into()], Vec::new())
        .unwrap();
    let refused = space.refuse_start(start.id.clone(), "no such folder".into());
    assert_eq!(refused, Ok(true));
    let refused = space.starts().unwrap().remove(0);
    assert_eq!(refused.state, BridgeStartState::Refused);
    assert_eq!(refused.refused.as_deref(), Some("no such folder"));
    let before = starts.lock().unwrap().len();
    assert_eq!(space.retry_start(start.id.clone()), Ok(true));
    assert_eq!(starts.lock().unwrap().len(), before + 1, "a host hears it");
    let retried = space.starts().unwrap().remove(0);
    assert_eq!(
        (retried.state, retried.refused),
        (BridgeStartState::Ready, None)
    );
    let id = || start.id.clone();
    assert_eq!(
        space.send_starts(vec![id()], "thread-6".into(), None, None),
        Ok(true)
    );
    assert_eq!(
        space.send_starts(vec![id()], "thread-7".into(), None, None),
        Ok(false)
    );
    assert_eq!(space.unsend_start(id(), "thread-6".into()), Ok(true));
    assert_eq!(
        space.send_starts(vec![id()], "thread-7".into(), None, None),
        Ok(true)
    );
    let ran = space.accept_start(start.id.clone(), None).unwrap().unwrap();
    assert_eq!((ran.failure, ran.action.is_some()), (None, true));
    assert!(space.starts().unwrap().is_empty());
    let found = space.row_of_thread("studio".into(), "thread-7".into());
    assert_eq!(found.unwrap().unwrap().row, row);
    let last = space.find(query!(Automations)).automations.remove(0).last;
    assert_eq!(last.unwrap().assigned, 1);
    assert_eq!(space.accept_start(start.id.clone(), None), Ok(None));
    let before = starts.lock().unwrap().len();
    assert_eq!(space.start_order(id(), None), Ok(None));
    assert_eq!(starts.lock().unwrap().len(), before + 1);
    assert_eq!(
        space.send_starts(vec![start.id], "thread-8".into(), None, None),
        Ok(false)
    );
}

fn assigned_by_a_button(space: &Space) -> (String, impl Fn() -> String) {
    let table = space.table("Tickets");
    let button = space.field(&table, "Assign", BridgeFieldKind::Button);
    let row = space.row(&table);
    let assign = BridgeStep {
        assign: Some(new_thread(space)),
        ..step(BridgeStepKind::Assign)
    };
    let clicked = BridgeTriggerKind::Clicked;
    let setup = when(clicked, &table, Some(&button), vec![assign]);
    let create = mutation!(CreateAutomation, automation_setup = setup);
    let automation = space.make(create).automation.unwrap();
    let on = mutation!(SetAutomationOn, automation = &automation, on = true);
    space.make(on);
    let press = move || {
        let pressed = space.press(table.clone(), row.clone(), button.clone());
        pressed.unwrap();
        space.starts().unwrap().remove(0).id
    };
    (automation, press)
}

#[test]
fn a_test_shows_the_message_and_without_an_agent_asks_no_host() {
    let space = Space::new("test-alone");
    let (automation, _) = assigned_by_a_button(&space);
    let shown = space.test_message(automation.clone()).unwrap();
    assert!(shown.message.ends_with("Task\nFix the ticket"));
    let ran = space.test_without_agent(automation).unwrap();
    assert_eq!(ran.failure, None);
    assert!(space.starts().unwrap().is_empty());
}

#[test]
fn a_canceled_start_stays_only_while_a_host_may_have_it() {
    let space = Space::new("cancel");
    let (_, press) = assigned_by_a_button(&space);
    assert_eq!(space.cancel_start(press()), Ok(true));
    assert!(space.starts().unwrap().is_empty(), "never sent");
    let start = press();
    space
        .confirm_starts(vec![start.clone()], Vec::new())
        .unwrap();
    space
        .send_starts(vec![start.clone()], "thread-1".into(), None, None)
        .unwrap();
    assert_eq!(space.cancel_start(start.clone()), Ok(true));
    let left = space.starts().unwrap().remove(0);
    assert_eq!(left.state, BridgeStartState::Canceled);
    assert_eq!(space.drop_start(start), Ok(true));
    assert!(space.starts().unwrap().is_empty());
}

#[test]
fn the_rows_of_one_press_share_a_thread_that_hears_which_row_left() {
    let space = Space::new("together");
    let table = space.table("Tickets");
    let button = space.field(&table, "Assign", BridgeFieldKind::Button);
    let rows: Vec<String> = (0..3).map(|_| space.row(&table)).collect();
    let mut to = new_thread(&space);
    to.thread.as_mut().unwrap().together = true;
    let assign = BridgeStep {
        assign: Some(to),
        ..step(BridgeStepKind::Assign)
    };
    let clicked = BridgeTriggerKind::Clicked;
    let setup = when(clicked, &table, Some(&button), vec![assign]);
    let create = mutation!(CreateAutomation, automation_setup = setup);
    let automation = space.make(create).automation.unwrap();
    let on = mutation!(SetAutomationOn, automation = &automation, on = true);
    space.make(on);
    let press = BridgeRowsPress {
        table: table.clone(),
        rows: rows.clone(),
        field: button,
    };
    space
        .press_rows(press, every(&table), asks(None, 0))
        .unwrap();
    let starts = space.starts().unwrap();
    assert_eq!(starts.len(), 3);
    let mut shared = starts.iter().map(|start| &start.together);
    assert!(starts[0].together.is_some() && shared.all(|id| *id == starts[0].together));
    assert!(starts.iter().all(|start| !start.gathers));
    let ids: Vec<String> = starts.into_iter().map(|start| start.id).collect();
    space.confirm_starts(ids.clone(), Vec::new()).unwrap();
    let order = space.start_order(ids[0].clone(), None).unwrap().unwrap();
    let ordered: Vec<String> = order.rows.into_iter().map(|row| row.start).collect();
    assert_eq!((ordered.len(), order.left), (3, Vec::new()));
    let sent = space.send_starts(ordered, "thread-1".into(), None, Some(order.message));
    assert_eq!(sent, Ok(true));
    space.accept_start(ids[0].clone(), None).unwrap().unwrap();
    let last = space.find(query!(Automations)).automations.remove(0).last;
    let last = last.unwrap();
    assert_eq!((last.assigned, last.threads), (3, 1));
    let on = |thread: &str| BridgeThreadPlace {
        host: "studio".into(),
        thread: thread.into(),
    };
    let known = || space.shared_threads(vec![on("thread-0"), on("thread-1")]);
    assert_eq!(known().unwrap().tables, std::slice::from_ref(&table));
    space.make(mutation!(RemoveRow, block = &table, row = &rows[1]));
    let taken = known().unwrap().taken_out.remove(0);
    assert_eq!((&*taken.thread, &taken.rows[..]), ("thread-1", &rows[1..2]));
    assert!(taken.message.contains(&rows[1]));
    space
        .forget_taken_out(taken.host, taken.thread, taken.rows)
        .unwrap();
    assert!(known().unwrap().taken_out.is_empty());
    let left = space.row_of_thread("studio".into(), "thread-1".into());
    assert_eq!(left.unwrap().unwrap().others.len(), 1);
}

#[test]
fn a_step_for_an_agent_and_a_new_thread_at_once_says_what_is_wrong() {
    let space = Space::new("both");
    let table = space.table("Tickets");
    let assign = BridgeAssign {
        agent: Some(BridgeNamedAgent {
            id: "builder".into(),
            name: "Builder".into(),
        }),
        ..new_thread(&space)
    };
    let both = BridgeStep {
        assign: Some(assign),
        ..step(BridgeStepKind::Assign)
    };
    let setup = when(BridgeTriggerKind::RowAdded, &table, None, vec![both]);
    let refused = space.apply(mutation!(CreateAutomation, automation_setup = setup));
    assert!(
        refused
            .unwrap_err()
            .contains("both an agent and a new thread")
    );
}

#[test]
fn a_step_changes_the_rows_that_match_and_the_test_names_them() {
    let space = Space::new("change-rows");
    let (trips, tasks) = (space.table("Trips"), space.table("Tasks"));
    let close = space.field(&trips, "Close", BridgeFieldKind::Button);
    let trip = space.field(&tasks, "Trip", BridgeFieldKind::Link);
    space.make(mutation!(
        SetFieldLink,
        block = &tasks,
        field = &trip,
        link = &trips
    ));
    let note = space.field(&tasks, "Note", BridgeFieldKind::Text);
    let lisbon = space.row(&trips);
    let to_lisbon = BridgeCell {
        links: vec![BridgeLinkedRow {
            id: lisbon.clone(),
            name: String::new(),
            page: false,
            shown_id: None,
            table: None,
            moved: None,
        }],
        ..cell(BridgeCellKind::Links)
    };
    let rows: Vec<_> = (0..23).map(|_| space.row(&tasks)).collect();
    for row in &rows[..22] {
        space.fill(&tasks, row, &trip, to_lisbon.clone());
    }
    let given = |field: &String, change, value, from_row| BridgeStepCell {
        field: field.clone(),
        value,
        from: None,
        from_row,
        change,
    };
    let left = written(BridgeCellKind::Text, "Left over");
    let change = BridgeStep {
        table: Some(tasks.clone()),
        filters: vec![BridgeFilter {
            field: trip.clone(),
            matches: BridgeMatch::ThisRow,
            value: None,
            until: None,
            moving: None,
        }],
        cells: vec![
            given(&note, BridgeCellChange::Set, Some(left.clone()), false),
            given(&trip, BridgeCellChange::Remove, None, true),
        ],
        ..step(BridgeStepKind::ChangeRows)
    };
    let setup = when(
        BridgeTriggerKind::Clicked,
        &trips,
        Some(&close),
        vec![change],
    );
    let create = mutation!(CreateAutomation, automation_setup = setup.clone());
    let automation = space.make(create).automation.unwrap();
    let listed = || space.find(query!(Automations)).automations.remove(0);
    assert_eq!(listed().setup, setup);

    let mut planned = space.test_plan(automation).unwrap().steps.remove(0);
    assert_eq!(planned.what, "change 22 rows in “Tasks”");
    assert_eq!((planned.rows.len(), planned.more), (3, 19));
    let named: Vec<_> = planned.fields.iter().map(|field| &field.id).collect();
    assert_eq!(named, [&trip, &note]);
    let row = planned.rows.remove(0);
    assert_eq!(row.hidden, Vec::<String>::new());
    let [text, linked] = &row.changes[..] else {
        panic!("two changes, not {:?}", row.changes)
    };
    assert_eq!(
        (&text.before.kind, &text.after),
        (&BridgeCellKind::Empty, &left)
    );
    assert_eq!((&text.field, &linked.field), (&note, &trip));
    assert_eq!(linked.before.links[0].id, lisbon);
    assert_eq!(linked.after.links, []);

    let ran = space.press(trips, lisbon, close).unwrap().remove(0);
    assert_eq!(ran.failure, None);
    let last = listed().last.unwrap();
    assert_eq!((last.changed, last.set), (22, 0));
    let shown = space.find(query!(Rows, block = &tasks)).rows;
    let noted = |row: &&crate::api::database::BridgeRow| {
        let held = |field: &str| row.cells.iter().find(|held| held.field == field);
        held(&note).is_some_and(|held| held.value == left) && held(&trip).is_none()
    };
    assert_eq!(shown.iter().filter(noted).count(), 22);
}
