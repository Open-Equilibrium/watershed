use super::{Dir, Permissions, Store, agents, new_agent};
use crate::AgentChangeKind::{Instructions, RoutineAdded, RoutineChanged, RoutineRemoved};
use crate::service::liquid;
use serde_json::{Value, json};

const FIRST: &str = "2026-01-01T00:00:00.000Z";
const SECOND: &str = "2026-01-02T00:00:00.000Z";

fn task(id: &str, created: &str, title: &str) -> Value {
    json!({
        "id":id, "createdAt":created, "title":title, "prompt":"A private prompt", "enabled":true,
        "schedule":{"type":"interval","everyMs":300000}, "threadId":"thread-1",
        "runtimeMode":"full-access"
    })
}

#[test]
fn a_change_is_shown_in_full_only_for_a_routine_liquid_made_here_now_or_earlier() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let new = new_agent(Permissions::FullAccess);
    let agent = agents::create(&store.db(), &home, &new, "thread-1").unwrap();
    let first = task("own", FIRST, "Own");
    let second = task("own", SECOND, "Own");
    for made in [&first, &second] {
        liquid::record(&store.db(), made, made).unwrap();
    }
    let mut undated = first.clone();
    undated.as_object_mut().unwrap().remove("createdAt");
    let reused = task("own", "2026-01-03T00:00:00.000Z", "Reused");
    let edited = task("own", FIRST, "Edited");
    let shown = [
        (Instructions, None, Some("text".to_owned())),
        (
            RoutineChanged,
            Some(first.to_string()),
            Some(edited.to_string()),
        ),
        (RoutineRemoved, Some(first.to_string()), None),
        (RoutineAdded, None, Some(second.to_string())),
    ];
    let hidden = [
        (RoutineRemoved, Some(undated.to_string()), None),
        (RoutineAdded, None, Some(reused.to_string())),
        (
            RoutineChanged,
            Some(second.to_string()),
            Some(reused.to_string()),
        ),
        (RoutineAdded, None, Some("damaged".to_owned())),
    ];
    for change in shown.iter().chain(&hidden) {
        agents::record(
            &store.db(),
            &agent.id,
            "thread-1",
            Some(1),
            true,
            change.clone(),
        )
        .unwrap();
    }
    let db = store.db();
    let changes = liquid::shown(&db, agents::changes(&db, &agent.id).unwrap()).unwrap();
    for (change, (kind, before, after)) in changes.iter().zip(&shown) {
        assert!(!change.outside_liquid);
        assert_eq!(
            (&change.kind, &change.before, &change.after),
            (kind, before, after)
        );
    }
    assert!(
        changes[shown.len()..]
            .iter()
            .all(|change| change.outside_liquid
                && change.held
                && change.kind == RoutineChanged
                && change.before.is_none()
                && change.after.is_none()
                && change.routine.is_none())
    );
    assert!(!crate::routines::is_liquids(&db, &first).unwrap());
}

#[test]
fn a_change_that_does_not_tell_whether_it_is_outside_liquid_is_not_read() {
    let told = json!({
        "id":1, "thread":"thread-1", "turn":null, "kind":RoutineRemoved, "before":null,
        "after":null, "routine":null, "created_ms":1, "undone":false, "held":true,
        "outside_liquid":true, "shown_in":"thread-1", "applies":false
    });
    let read = |told: &Value| serde_json::from_value::<crate::AgentChange>(told.clone());
    assert!(read(&told).unwrap().outside_liquid);
    let mut untold = told;
    untold.as_object_mut().unwrap().remove("outside_liquid");
    let refused = read(&untold).unwrap_err().to_string();
    assert!(refused.contains("outside_liquid"), "{refused}");
}

#[test]
fn an_agent_made_in_liquid_takes_along_only_the_routines_liquid_manages() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let new = new_agent(Permissions::FullAccess);
    let agent = agents::create(&store.db(), &home, &new, "thread-1").unwrap();
    let [own, host, stranger] = ["own", "host", "stranger"].map(|id| task(id, FIRST, id));
    liquid::record(&store.db(), &own, &own).unwrap();
    crate::routines::made(&store.db(), &host).unwrap();
    let all = vec![own.clone(), host.clone(), stranger];
    let goes = || liquid::carried(&store, &agent, all.clone()).unwrap();
    assert_eq!(goes(), [own.clone(), host]);
    let sql = "INSERT INTO liquid_agent VALUES (?1)";
    store.db().execute(sql, [&agent.id]).unwrap();
    assert_eq!(goes(), [own]);
}

#[test]
fn a_waiting_review_of_a_routine_is_bound_to_its_copy_only_while_it_applies() {
    use crate::agents::{AgentCarry, CarriedChange};
    use crate::service::adoption::arrived_waiting;
    use crate::service::carry::carried_change;
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let read = |text: &Option<String>| {
        text.as_ref()
            .map(|text| serde_json::from_str(text).unwrap())
    };
    let arrive = |before: Option<&Value>,
                  after: Option<&Value>,
                  routines: &[Value],
                  list: &[Value],
                  placed: &[Value]| {
        let change = crate::AgentChange {
            id: 1,
            thread: "thread-1".into(),
            turn: Some(1),
            kind: match (before, after) {
                (None, _) => RoutineAdded,
                (_, None) => RoutineRemoved,
                _ => RoutineChanged,
            },
            before: before.map(Value::to_string),
            after: after.map(Value::to_string),
            routine: None,
            created_ms: 7,
            undone: false,
            outcome: None,
            held: true,
            outside_liquid: false,
            shown_in: "thread-1".into(),
            applies: true,
        };
        let list = json!({"tasks": list});
        let carried: CarriedChange = carried_change(&store.db(), change, routines, &list).unwrap();
        let carry = AgentCarry {
            name: "news-bot".into(),
            title: "news-bot".into(),
            icon: String::new(),
            named: true,
            model: new_agent(Permissions::Auto).model,
            permissions: Permissions::Supervised,
            files: Vec::new(),
            routines: routines.to_vec(),
            handoff: "move".into(),
            set: None,
            waiting: vec![carried],
        };
        let mut here = arrived_waiting("agent-b", &carry, placed, Permissions::Supervised).unwrap();
        let here = here.remove(0);
        assert_eq!(here.created_ms, 7);
        (read(&here.before), read(&here.after))
    };
    let with = |task: &Value, key: &str, value: Value| {
        let mut task = task.clone();
        task[key] = value;
        task
    };
    let old = agents::observed_routine(&task("own", FIRST, "Own"));
    let wanted = with(&old, "prompt", json!("Another prompt"));
    let here = crate::arrival::routine_id("agent-b", 0, &old);
    let placed = with(
        &task(&here, SECOND, "Own"),
        "runtimeMode",
        json!("approval-required"),
    );
    let local = std::slice::from_ref(&placed);

    let at = std::slice::from_ref(&old);
    let applied = arrive(Some(&old), Some(&wanted), at, at, local);
    let expected = with(&placed, "prompt", json!("Another prompt"));
    assert_eq!(applied, (Some(placed.clone()), Some(expected)));
    assert_eq!(
        arrive(Some(&old), None, at, at, local),
        (Some(placed.clone()), None)
    );
    for (key, value) in [
        ("createdAt", json!(SECOND)),
        ("prompt", json!("A person's edit")),
        ("gateScript", json!("exit 1")),
        ("sendMode", json!("auto")),
        ("runtimeMode", json!("auto-accept-edits")),
        ("enabled", json!(false)),
    ] {
        let now = [with(&old, key, value)];
        for after in [Some(&wanted), None] {
            let (before, _) = arrive(Some(&old), after, &now, &now, local);
            let before = before.unwrap();
            assert!(!agents::same_routine(&before, &placed), "{key}");
            assert_eq!(before["title"], "Own");
        }
    }
    let gated = with(&wanted, "gateScript", json!("exit 1"));
    let (before, _) = arrive(Some(&old), Some(&gated), at, at, local);
    assert!(!agents::same_routine(&before.unwrap(), &placed));

    let fresh = with(&old, "threadMode", json!("fresh_session"));
    let (before, proposed) = arrive(None, Some(&fresh), &[], &[], &[]);
    let proposed = proposed.unwrap();
    assert_eq!(before, None);
    assert_eq!(proposed["threadMode"], "fresh_session");
    assert_eq!(agents::routine_identity(&proposed), Some((&*here, FIRST)));
    assert_eq!(proposed["runtimeMode"], "approval-required");
    let taken = [task("own", SECOND, "Own")];
    let (_, proposed) = arrive(None, Some(&old), &[], &taken, &[]);
    let proposed = proposed.unwrap();
    assert_eq!(proposed["title"], "Own");
    assert_eq!(agents::routine_identity(&proposed), None);
}
