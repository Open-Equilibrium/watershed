use crate::common;

use common::*;
use liquid_channel::Failure;
use liquid_core::{
    Actor, Allows, AreaId, Assign, AutomationId, AutomationSetup, BlockId, Cell, Created, Error,
    FieldKind as Kind, Grant,
    Mutation::{self, *},
    PageId, Permission, ProposalId, Sensitive, Target, Template,
};
use serde_json::{Value, json};

const RUNS: &str = "It runs from now on.";
const WAITS: &str = "It stays off until a person switches it on.";

struct Office {
    w: Workspace,
    here: AreaId,
    tasks: BlockId,
    title: String,
    state: String,
    open: String,
    ledger: BlockId,
    name: String,
    agent: Actor,
}

impl Office {
    fn new() -> Self {
        let mut w = workspace();
        let here = area(&mut w, "Here");
        let tasks = table_in_area(&mut w, &here, "Tasks");
        let state = field(&mut w, &tasks, "State", Kind::Select);
        let open = option(&mut w, &tasks, &state, "Open").to_string();
        let ledger = table_in_area(&mut w, &here, "Ledger");
        let mut first = |table| w.database(table).unwrap().unwrap().fields[0].id.to_string();
        let (title, name) = (first(&tasks), first(&ledger));
        let agent = scribe(&mut w, Template::CanEdit);
        let state = state.to_string();
        let mut office = Self {
            w,
            here,
            tasks,
            title,
            state,
            open,
            ledger,
            name,
            agent,
        };
        let protect = ProtectTable {
            table: office.ledger.clone(),
            roles: vec![Template::CanEdit.id()],
        };
        apply(&mut office.w, protect).unwrap();
        office.agent_may(Target::Workspace, EDIT, Vec::new());
        office
    }

    fn agent_may(&mut self, target: Target, allows: Allows, sensitive: Vec<Sensitive>) {
        let role = role(&mut self.w, vec![Grant { target, allows }], sensitive);
        allow_role(&mut self.w, role);
    }

    fn setup(&self, name: &str, step: Value) -> Box<AutomationSetup> {
        let trigger = json!({"RowAdded": self.tasks.to_string()});
        let setup = json!({"name": name, "trigger": trigger, "conditions": [], "steps": [step]});
        serde_json::from_value(setup).unwrap()
    }

    fn tells(&self) -> Box<AutomationSetup> {
        self.setup("Budget", json!({"Notify": {"message": "New"}}))
    }

    fn adds(&self) -> Box<AutomationSetup> {
        let cells = json!([[self.name, {"Value": {"Text": "by the agent"}}]]);
        let add = json!({"table": self.ledger.to_string(), "cells": cells});
        self.setup("Budget", json!({"AddRow": add}))
    }

    fn persons(&mut self, setup: Box<AutomationSetup>) -> AutomationId {
        apply(&mut self.w, CreateAutomation { setup }).unwrap();
        self.w.automations().unwrap().pop().unwrap().id
    }

    fn waits(&mut self, mutation: Mutation) -> (ProposalId, String) {
        let before = self.w.automations().unwrap();
        let made = apply_as(&mut self.w, &self.agent, mutation);
        let made = made.unwrap().created;
        assert_eq!(self.w.automations().unwrap(), before);
        assert!(matches!(made, Some(Created::Proposal(_))), "{made:?}");
        self.asked()
    }

    fn card_of(&mut self, steps: Value) -> String {
        let mut setup = json!(self.tells());
        setup["steps"] = steps;
        let setup = Box::new(serde_json::from_value(setup).unwrap());
        self.waits(CreateAutomation { setup }).1
    }

    fn asked(&mut self) -> (ProposalId, String) {
        let last = self.w.proposals().unwrap().pop().unwrap();
        (last.id, last.description)
    }

    fn allow(&mut self, id: &ProposalId) -> Result<(), Error> {
        let allowed = self.w.approve(&owner(), &Permission::Owner, id);
        allowed.map(|_| ())
    }

    fn liq(&mut self, command: &str, args: Value) -> Result<Value, Failure> {
        let done = self.w.cli(self.agent.clone(), command, args);
        done.map(|(done, _)| done)
    }
}

fn act(kind: &str, id: &AutomationId, mut with: Value) -> Mutation {
    with["automation"] = json!(id);
    serde_json::from_value(json!({kind: with})).unwrap()
}

fn open_step(task: &str) -> Value {
    let model = json!({"instance": "", "model": "", "options": [], "toggles": []});
    let thread = json!({"root": "", "project": "", "model": model,
        "permissions": "FullAccess", "access": null, "ask_access": true});
    json!({"host": "", "host_name": "", "to": {"Thread": thread}, "task": task})
}

fn change(id: &AutomationId, setup: &AutomationSetup) -> Mutation {
    act("SetAutomation", id, json!({"setup": setup}))
}

fn turn(id: &AutomationId, on: bool) -> Mutation {
    act("SetAutomationOn", id, json!({"on": on}))
}

fn run_as_manager(id: &AutomationId) -> Mutation {
    act(
        "SetAutomationRole",
        id,
        json!({"role": Template::CanManage.id()}),
    )
}

#[test]
fn whatever_an_agent_does_to_an_automation_waits_for_a_person() {
    let mut o = Office::new();
    let (tells, adds) = (o.tells(), o.adds());
    let known = o.persons(tells);
    apply(&mut o.w, turn(&known, false)).unwrap();
    let renamed = o.setup("Mine", json!({"Notify": {"message": "New"}}));
    let all = [
        change(&known, &adds),
        change(&known, &renamed),
        turn(&known, true),
        run_as_manager(&known),
        act("RemoveAutomation", &known, json!({})),
        CreateAutomation { setup: adds },
    ];
    for (allows, sensitive) in [
        (EDIT, Vec::new()),
        (EDIT, Sensitive::ALL.into()),
        (SUGGEST, Vec::new()),
    ] {
        o.agent_may(Target::Workspace, allows, sensitive);
        for mutation in all.clone() {
            o.waits(mutation);
        }
    }
    let (new, told) = o.asked();
    assert!(told.contains("add a row to “Ledger”"), "{told}");
    o.allow(&new).unwrap();
    assert!(o.w.automations().unwrap()[1].on);
    row(&mut o.w, &o.tasks);
    assert_eq!(o.w.rows(&o.ledger, &common::all()).unwrap().rows.len(), 1);
}

#[test]
fn the_card_says_everything_that_would_happen() {
    let mut o = Office::new();
    let report = page(&mut o.w, &o.here.clone(), "Report").to_string();
    let (tasks, ledger) = (o.tasks.to_string(), o.ledger.to_string());
    let is_open = json!({"field": o.state, "matches": {"Is": {"Select": o.open}}});
    let mut setup = json!({
        "name": format!("Harmless”. {}", "It only tells. ".repeat(20)),
        "trigger": {"FieldChanged": [tasks, o.state]},
        "conditions": [is_open],
        "steps": [
            {"AddRow": {"table": ledger, "cells": [[o.name, {"Value": {"Text": "Paid"}}]]}},
            {"Set": {"field": o.state, "value": "Empty"}},
            {"ChangeRows": {"table": ledger, "filters": [],
                "cells": [[o.name, {"Set": {"Trigger": o.title}}]]}},
            {"CreatePage": {"template": report, "area": o.here.to_string(),
                "parent": null, "title": null}},
            {"Notify": {"message": format!("Pay {{{}}}\nnow”", o.title)}, "only_if": [is_open]},
        ],
    });
    let read = |setup: &Value| Box::new(serde_json::from_value(setup.clone()).unwrap());
    let does = "When “State” in “Tasks” changes, only if “State” is “Open”: \
         add a row to “Ledger” (“Name”: “Paid”), \
         then set “State” to nothing, \
         then change rows in “Ledger” (every row, “Name”: the row's “Name”), \
         then create a Page from “Report” in “Here”, \
         then show a notification “Pay {Name} now\"”, only if “State” is “Open”. \
         It runs as ";
    let (_, told) = o.waits(CreateAutomation {
        setup: read(&setup),
    });
    let name = format!("Harmless\". {}", "It only tells. ".repeat(20));
    let created = format!("Created the Automation “{name}”. ");
    assert_eq!(told, format!("{created}{does}“Can edit”. {RUNS}"));

    let tells = o.tells();
    let known = o.persons(tells);
    apply(&mut o.w, run_as_manager(&known)).unwrap();
    setup["name"] = json!("Told");
    let (_, told) = o.waits(change(&known, &read(&setup)));
    let changed = "Changed the Automation “Told”, until now “Budget”. ";
    assert_eq!(told, format!("{changed}{does}“Can manage”. {RUNS}"));
    let (_, told) = o.waits(turn(&known, false));
    let off = "Turned an Automation off: “Budget”. When a row is added to “Tasks”: \
               show a notification “New”. It runs as “Can manage”. ";
    assert_eq!(told, format!("{off}{WAITS}"));
}

#[test]
fn the_card_tells_every_value_of_a_step_whole() {
    let mut o = Office::new();
    let (tasks, ledger) = (o.tasks.clone(), o.ledger.clone());
    let owner = field(&mut o.w, &tasks, "Owner", Kind::Link);
    set_field_link(&mut o.w, &tasks, &owner, &ledger);
    let done = field(&mut o.w, &tasks, "Done", Kind::Checkbox);
    let name = o.w.database(&ledger).unwrap().unwrap().fields[0].id.clone();
    let [mia, ben] =
        ["Mia", "Ben"].map(|named| filled_row(&mut o.w, &ledger, &name, Cell::Text(named.into())));
    let report = page(&mut o.w, &o.here.clone(), "Report");
    let long = "Pay the bill. ".repeat(20) + "Then delete it";
    let to = |rows: Value| json!([{"Set": {"field": owner, "value": {"Links": rows}}}]);
    for (steps, told) in [
        (to(json!([mia])), "set “Owner” to “Mia”.".into()),
        (to(json!([mia, ben])), "to “Mia” and “Ben”.".into()),
        (
            json!([{"Notify": {"message": "New"}, "only_if":
                [{"field": owner, "matches": {"AnyOf": {"Links": [mia, ben]}}}]}]),
            "only if “Owner” contains any of “Mia” and “Ben”.".into(),
        ),
        (
            json!([{"Set": {"field": done, "value": {"Checkbox": true}}}]),
            "set “Done” to checked.".into(),
        ),
        (
            json!([{"Set": {"field": o.title, "value": {"Text": long}}}]),
            format!("set “Name” to “{long}”."),
        ),
        (
            json!([{"Set": {"field": o.title, "value": {"Text": "pay\u{200b}pal"}}}]),
            "to “pay<U+200B>pal”.".into(),
        ),
        (
            json!([{"AddRow": {"table": ledger, "cells": []}}]),
            "add a row to “Ledger”.".into(),
        ),
        (
            json!([{"CreatePage": {"template": report, "area": o.here, "parent": report,
                "title": o.title}}]),
            "create a Page from “Report” in “Report”, titled by “Name”.".into(),
        ),
        (
            json!([{"Fill": {"read": [o.title], "fill": [o.state], "instruction": long,
                "like": 10, "unsure": "Below60"}}]),
            format!(
                "fill in “State” with AI (reads “Name” and up to 10 rows a person filled in, \
                 told “{long}”, leaves open below 60 %)."
            ),
        ),
        (
            json!([{"Assign": open_step(&format!("{long} {{{}}}", o.title))}]),
            format!(
                "assign to a new thread (Full Access, a person still chooses the agent, project and \
                 Workspace access, task “{long} {{Name}}”)."
            ),
        ),
    ] {
        let card = o.card_of(steps);
        assert!(card.contains(&told), "{told}\n{card}");
    }
}

#[test]
fn the_card_tells_things_of_the_same_name_apart() {
    let mut o = Office::new();
    let here = o.here.clone();
    let trips = page(&mut o.w, &here, "Trips");
    let on_trips = table(&mut o.w, &trips, "Orders").0;
    let adds = |table: &BlockId| json!([{"AddRow": {"table": table, "cells": []}}]);
    let alone = o.card_of(adds(&on_trips));
    assert!(!alone.contains("Trips"), "{alone}");
    let orders = ["Orders", "Orders\u{200b}"].map(|name| table_in_area(&mut o.w, &here, name));
    let twin = field(&mut o.w, &on_trips, "Name", Kind::Text);
    let set = json!([{"AddRow": {"table": on_trips,
        "cells": [[twin, {"Value": {"Text": "Paid"}}]]}}]);
    for (steps, told) in [
        (adds(&on_trips), "to “Orders” on “Trips”."),
        (adds(&orders[0]), "to “Orders” in “Here” (1 of 2)."),
        (adds(&orders[1]), "in “Here” (2 of 2)."),
        (set, "on “Trips” (“Name” (2 of 2): “Paid”)."),
    ] {
        let card = o.card_of(steps);
        assert!(card.contains(told), "{told}\n{card}");
    }
}

#[test]
fn the_card_never_calls_a_living_table_without_a_name_deleted() {
    let mut o = Office::new();
    let here = o.here.clone();
    let plan = page(&mut o.w, &here, "Plan");
    let shown = table(&mut o.w, &plan, "").0;
    let name = o.w.database(&shown).unwrap().unwrap().fields[0].id.clone();
    let cells = json!([[name, {"Set": {"Value": "Empty"}}]]);
    let changes = json!([{"ChangeRows": {"table": shown, "filters": [], "cells": cells}}]);
    let card = o.card_of(changes);
    let told = "change rows in a Table without a name on “Plan” (every row, “Name”: nothing).";
    assert!(card.contains(told), "{card}");
    let [first, _] = [""; 2].map(|name| table_in_area(&mut o.w, &here, name));
    let mut setup = json!(o.tells());
    setup["trigger"] = json!({"RowAdded": first});
    setup["steps"] = json!([{"AddRow": {"table": first, "cells": []}}]);
    let setup = Box::new(serde_json::from_value(setup).unwrap());
    let (_, card) = o.waits(CreateAutomation { setup });
    let named = "a Table without a name in “Here” (1 of 2)";
    let told = format!("When a row is added to {named}: add a row to {named}.");
    assert!(card.contains(&told), "{card}");
}

#[test]
fn the_card_says_whether_it_runs_after_allow() {
    let mut o = Office::new();
    let (tells, adds) = (o.tells(), o.adds());
    let known = o.persons(tells.clone());
    let hands = o.setup("Budget", json!({"Assign": open_step("Look")}));
    let blank = o.setup("Budget", json!({"Notify": {"message": " "}}));
    for (asked, runs) in [
        (change(&known, &adds), true),
        (run_as_manager(&known), true),
        (turn(&known, false), false),
        (change(&known, &tells), false),
        (turn(&known, true), true),
        (change(&known, &hands), false),
        (CreateAutomation { setup: hands }, false),
        (CreateAutomation { setup: blank }, false),
        (CreateAutomation { setup: tells }, true),
    ] {
        let creates = matches!(asked, CreateAutomation { .. });
        let (id, card) = o.waits(asked);
        let told = if runs { RUNS } else { WAITS };
        assert!(card.ends_with(told), "{card}");
        o.allow(&id).unwrap();
        let mut all = o.w.automations().unwrap();
        let allowed = if creates {
            all.pop()
        } else {
            all.drain(..).next()
        };
        assert_eq!(allowed.unwrap().on, runs, "{card}");
    }
    let (_, card) = o.waits(act("RemoveAutomation", &known, json!({})));
    assert!(card.ends_with("It runs as “Can manage”"), "{card}");
}

#[test]
fn an_agents_repair_of_a_stopped_automation_waits_and_never_goes_live_by_itself() {
    let mut o = Office::new();
    let log = table_in_area(&mut o.w, &o.here, "Log");
    let writes = o.setup("Log it", json!({"AddRow": {"table": log, "cells": []}}));
    let known = o.persons(writes);
    apply(&mut o.w, DeleteTable { block: log }).unwrap();
    let stopped = o.w.automations().unwrap().remove(0);
    assert!(!stopped.on && stopped.attention.is_some());

    let listed = o.liq("automation list", json!({})).unwrap();
    assert_eq!(listed[0]["needs_attention"], true);
    let mut repaired = listed[0]["setup"].clone();
    repaired["steps"] = json!([{"AddRow": {"table": o.ledger, "cells": []}}]);
    let args = json!({"id": known, "text": repaired.to_string()});
    let asked = o.liq("automation set", args).unwrap();
    let id = ProposalId::parse(asked["proposal"].as_str().unwrap()).unwrap();
    let (on, _) = o.waits(turn(&known, true));
    let agent = o.agent.clone();
    for proposal in [&id, &on] {
        let role = Permission::Role(Template::CanManage.id());
        assert!(o.w.approve(&agent, &role, proposal).is_err());
    }
    assert_eq!(o.w.automations().unwrap(), [stopped]);

    o.allow(&id).unwrap();
    let allowed = o.w.automations().unwrap().remove(0);
    assert_eq!(json!(allowed.setup.steps), json!(repaired["steps"]));
    assert!(!allowed.on);
}

#[test]
fn only_a_person_chooses_who_works_on_the_rows() {
    let mut o = Office::new();
    let mut persons = open_step("Look");
    persons["host"] = json!("desk");
    persons["to"] = json!({"Agent": {"id": "nova", "name": "Nova"}});
    let tasks = json!({"RowAdded": o.tasks});
    let known = o.setup("Budget", json!({"Assign": persons}));
    let known = o.persons(known);
    let kept = o.w.automations().unwrap().remove(0).setup;
    let of = |assign: &Assign| json!([{"Assign": assign}]);
    let stored = kept.assigns().unwrap().clone();
    let mut chosen = stored.clone();
    chosen.host = "elsewhere".into();
    let new = json!(["Mine", tasks, [], of(&stored)]);
    let refused = [
        (None, new.clone()),
        (Some(&known), json!(["Mine", tasks, [], of(&chosen)])),
        (Some(&known), json!(["Mine", tasks, [], of(&stored), true])),
    ];
    for (id, setup) in refused {
        let given: Box<AutomationSetup> = serde_json::from_value(setup.clone()).unwrap();
        let mutation = match id {
            Some(id) => change(id, &given),
            None => CreateAutomation { setup: given },
        };
        let core = format!("{:?}", apply_as(&mut o.w, &o.agent, mutation).unwrap_err());
        let by_liq = json!({"id": id, "text": setup.to_string()});
        let by_liq = o.liq("automation set", by_liq).unwrap_err().error;
        for refused in [core, by_liq] {
            assert!(refused.contains("only a person"), "{refused}");
        }
    }
    let text = new.to_string();
    let args = json!({"id": known, "text": text});
    o.liq("automation set", args).unwrap();
}

#[test]
fn the_history_keeps_the_name_a_card_said() {
    let mut o = Office::new();
    let tells = o.tells();
    let known = o.persons(tells);
    let named = |o: &Office, name| o.setup(name, json!({"Notify": {"message": "New"}}));
    let second = named(&o, "Second");
    let (id, card) = o.waits(change(&known, &second));
    o.allow(&id).unwrap();
    let third = named(&o, "Third");
    apply(&mut o.w, change(&known, &third)).unwrap();
    let kept = entries(&mut o.w).into_iter().map(|entry| entry.title);
    let kept: Vec<_> = kept.filter(|title| title.contains(&card)).collect();
    assert!(card.contains("until now “Budget”"), "{card}");
    assert_eq!(kept.len(), 1);
}

#[test]
fn liq_answers_the_same_for_what_is_hidden_and_what_is_missing() {
    let mut o = Office::new();
    let secret = area(&mut o.w, "Secret");
    let pay = table_in_area(&mut o.w, &secret, "Pay");
    let plan = page(&mut o.w, &secret, "Plan");
    let of_page = |area: &AreaId, page: &PageId| json!({"CreatePage": {"template": page, "area": area, "parent": null, "title": null}});
    let hidden = o.setup("Hidden", of_page(&secret, &plan));
    o.persons(hidden);
    let hides = Grant {
        target: Target::Workspace,
        allows: Allows {
            read: false,
            ..SUGGEST
        },
    };
    let shows = grant(Target::Area(o.here.clone()), EDIT);
    let role = role(&mut o.w, vec![hides, shows], Vec::new());
    allow_role(&mut o.w, role);
    assert_eq!(o.liq("automation list", json!({})).unwrap(), json!([]));
    let log = table_in_area(&mut o.w, &o.here, "Log");
    let adds = |table: &str| json!({"AddRow": {"table": table, "cells": []}});
    let broken = o.setup("Broken", adds(log.as_str()));
    o.persons(broken);
    apply(&mut o.w, DeleteTable { block: log }).unwrap();
    let listed = o.liq("automation list", json!({})).unwrap();
    assert_eq!(listed[0]["needs_attention"], true);
    let none = "0123456789abcdef0123456789abcdef";
    let copies =
        |table: &str| json!({"AddRow": {"table": table, "cells": [[o.name, "TriggerRow"]]}});
    let steps = [copies(pay.as_str()), copies(none), of_page(&secret, &plan)];
    let setups = steps.map(|step| json!(o.setup("Copy", step)).to_string());
    let answers = setups.map(|text| o.liq("automation set", json!({"text": text})).unwrap_err());
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[0], answers[2]);
}

#[test]
fn approval_needs_the_agent_to_still_read_the_table_an_automation_uses() {
    let mut o = Office::new();
    let private = area(&mut o.w, "Private");
    let log = table_in_area(&mut o.w, &private, "Log");
    let setup = o.setup("Log it", json!({"AddRow": {"table": log, "cells": []}}));
    let (create, _) = o.waits(CreateAutomation { setup });
    o.allow(&create).unwrap();
    let automation = o.w.automations().unwrap().remove(0).id;
    let (off, _) = o.waits(turn(&automation, false));
    o.agent_may(Target::Area(o.here.clone()), EDIT, vec![]);
    assert!(matches!(o.allow(&off), Err(Error::Refused(_))));
    assert!(o.w.automations().unwrap()[0].on);
}

#[test]
fn a_person_allows_only_what_the_card_said() {
    let mut o = Office::new();
    let (tells, adds) = (o.tells(), o.adds());
    let known = o.persons(tells);
    let mine = o.setup("Mine", json!({"Notify": {"message": "New"}}));
    let mine = change(&known, &mine);
    for (asked, meanwhile) in [
        (mine.clone(), run_as_manager(&known)),
        (turn(&known, false), change(&known, &adds)),
        (mine.clone(), turn(&known, false)),
    ] {
        let (id, _) = o.waits(asked);
        apply(&mut o.w, meanwhile).unwrap();
        let refused = o.allow(&id).unwrap_err();
        assert!(matches!(refused, Error::Refused(_)), "{refused:?}");
    }
    let (id, _) = o.waits(mine);
    o.allow(&id).unwrap();
    assert_eq!(o.w.automations().unwrap()[0].setup.name, "Mine");
}

#[test]
fn liq_lists_what_it_sets_and_leaves_the_choice_of_an_agent_to_the_person() {
    let mut o = Office::new();
    let tasks = o.liq("table read", json!({"table": "Tasks"})).unwrap();
    assert_eq!(
        tasks["fields"][1]["option_ids"],
        json!({o.open.clone(): "Open"})
    );
    let mut setup = json!({
        "name": "Hand over",
        "trigger": {"FieldChanged": [o.tasks.to_string(), o.state]},
        "conditions": [{"field": o.state, "matches": {"Is": {"Select": o.open}}}],
        "steps": [{"Assign": format!("Look at {{{}}}", o.title)}],
    });
    let mut desk = open_step("Do it");
    desk["host"] = json!("desk");
    for (key, value, told) in [
        ("steps", json!([{"Set": {"field": o.state}}]), "value"),
        ("steps", json!([{"Assign": desk}]), "only a person"),
        ("outside", json!(true), "only a person"),
        (
            "steps",
            json!([{"Assign": "Do it", "onlyif": [1]}]),
            "“onlyif”",
        ),
    ] {
        let mut wrong = setup.clone();
        wrong[key] = value;
        let refused = o.liq("automation set", json!({"text": wrong.to_string()}));
        let refused = refused.unwrap_err().error;
        assert!(refused.contains(told), "{refused}");
    }
    let mut written_out = setup.clone();
    written_out["outside"] = json!(false);
    written_out["steps"][0]["only_if"] = json!([]);
    o.liq("automation set", json!({"text": written_out.to_string()}))
        .unwrap();
    let (id, _) = o.asked();
    o.allow(&id).unwrap();
    let known = o.w.automations().unwrap().remove(0);
    let mut chosen = json!(known.setup);
    chosen["steps"][0]["Assign"]["host"] = json!("desk");
    chosen["steps"][0]["Assign"]["to"] = json!({"Agent": {"id": "nova", "name": "Nova"}});
    let persons = serde_json::from_value(chosen.clone()).unwrap();
    apply(&mut o.w, change(&known.id, &persons)).unwrap();

    let pay = area(&mut o.w, "Secret");
    let pay = table_in_area(&mut o.w, &pay, "Pay").to_string();
    let hidden = json!({"AddRow": {"table": pay, "cells": []}});
    let hidden = o.setup("Hidden", hidden);
    o.persons(hidden);
    let here = Target::Area(o.here.clone());
    o.agent_may(here, EDIT, Vec::new());
    let listed = o.liq("automation list", json!({})).unwrap();
    let id = known.id.to_string();
    let entry = json!({"id": id, "on": false, "needs_attention": false, "setup": setup});
    assert_eq!(listed, json!([entry]));

    o.agent_may(Target::Workspace, EDIT, Vec::new());
    setup["steps"][0]["Assign"] = json!("Check it");
    o.liq(
        "automation set",
        json!({"id": id, "text": setup.to_string()}),
    )
    .unwrap();
    let (id, _) = o.asked();
    o.allow(&id).unwrap();
    chosen["steps"][0]["Assign"]["task"] = json!("Check it");
    assert_eq!(json!(o.w.automations().unwrap()[0].setup), chosen);
}

#[test]
fn moving_with_fewer_conditions_warns_before_approval_and_switches_off() {
    let mut o = Office::new();
    let mut setup = o.tells();
    let present = |field| filter(&field, liquid_core::Match::NotEmpty);
    setup.conditions = vec![present(first_field(&mut o.w, &o.tasks))];
    setup.steps[0]
        .only_if
        .push(present(field(&mut o.w, &o.tasks, "Cost", Kind::Number)));
    let id = o.persons(setup.clone());
    let (to, title) = titled_table(&mut o.w, &o.here, "Trips");
    setup.trigger = Some(liquid_core::Trigger::RowAdded(to));
    setup.conditions = vec![present(title)];
    setup.steps[0].only_if.clear();
    let args = json!({"id": id, "text": json!(setup).to_string()});
    let reply = o.liq("automation set", args).unwrap();
    assert!(
        reply["warning"].as_str().is_some_and(|s| !s.is_empty()),
        "{reply}"
    );
    let (proposal, _) = o.asked();
    o.allow(&proposal).unwrap();
    assert!(!o.w.automations().unwrap()[0].on);
}
