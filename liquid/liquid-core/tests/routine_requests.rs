use crate::common;

use common::*;
use liquid_channel::{Failure, MAX_ROUTINE_REQUESTS};
use liquid_core::{
    AgentProfileId, Error, LIQUID_AI, Mutation, RoutineBar, RoutineRequest, RoutineState,
    RoutineTimes, Template,
};
use serde_json::{Value, json};

fn agent() -> Workspace {
    let mut w = workspace();
    allow_grant(&mut w, "t", Template::CanView, None, None);
    w
}

fn call(w: &mut Workspace, thread: &str, command: &str, args: Value) -> Result<Value, Failure> {
    let profile = AgentProfileId::new("scribe");
    let actor = w.agent_actor("desk", thread, Some(&profile), &mut vec![])?;
    w.cli(actor, command, args).map(|(value, _)| value)
}

fn news() -> Value {
    json!({"title": "News", "text": "Read the news.", "at": "07:30", "on": "mon,fri"})
}

fn asked(w: &mut Workspace, args: Value) -> String {
    let told = call(w, "t", "routine add", args).unwrap();
    assert_eq!(told["state"], "waiting");
    told["routine"].as_str().unwrap().to_owned()
}

fn states(w: &mut Workspace) -> Vec<Value> {
    let told = call(w, "t", "routines", json!({})).unwrap();
    let listed = told["routines"].as_array().unwrap();
    listed
        .iter()
        .map(|routine| routine["state"].clone())
        .collect()
}

fn refused(w: &mut Workspace, key: &str, value: Value) -> Failure {
    let mut args = news();
    args[key] = value;
    call(w, "t", "routine add", args).unwrap_err()
}

#[test]
fn every_request_waits_with_the_thread_and_host_it_came_from() {
    let mut w = agent();
    let id = asked(&mut w, news());
    let waiting = w.waiting_routines().unwrap();
    assert!(matches!(
        &waiting[..],
        [RoutineRequest { id: known, host, thread, title, prompt, times, .. }]
            if *known == id && host == "desk" && thread == "t" && title == "News"
                && prompt == "Read the news."
                && *times == RoutineTimes::Daily { at: "07:30".into(), weekdays: vec![1, 5] }
    ));
    assert_eq!(states(&mut w), ["waiting"]);
    assert_eq!(asked(&mut w, news()), id, "the same request waits once");
    assert_eq!(w.waiting_routines().unwrap().len(), 1);
}

#[test]
fn a_request_needs_a_live_grant_when_made_and_again_when_added() {
    let mut w = workspace();
    let early = call(&mut w, "t", "routine add", news()).unwrap_err();
    assert_eq!(early.code, "no_grant");
    allow_grant(&mut w, "t", Template::CanView, None, None);
    let id = asked(&mut w, news());
    let (host, thread) = ("desk".into(), "t".into());
    let request = w.open_routine(&id).unwrap();
    assert_eq!(w.routine_bar(&request), Ok(None));
    apply(&mut w, Mutation::RevokeAgentGrant { host, thread }).unwrap();
    assert_eq!(w.waiting_routines().unwrap().len(), 1, "it can be declined");
    assert_eq!(w.routine_bar(&request), Ok(Some(RoutineBar::AccessEnded)));
    assert_eq!(w.begin_routine(&id), Err(Error::NoGrant));
    w.decline_routine(&id).unwrap();
    assert_eq!(w.waiting_routines().unwrap(), []);
}

#[test]
fn a_thread_sees_only_its_own_requests() {
    let mut w = agent();
    allow_grant(&mut w, "other", Template::CanManage, None, None);
    asked(&mut w, news());
    let told = call(&mut w, "other", "routines", json!({})).unwrap();
    assert_eq!(told, json!({"routines": []}));
}

#[test]
fn only_set_times_are_accepted() {
    let mut w = agent();
    let webhook = refused(&mut w, "webhook", json!(true));
    assert_eq!(webhook.code, "refused");
    assert!(webhook.error.contains("webhook"), "{}", webhook.error);
    for (key, value) in [
        ("every", json!("60")),
        ("at", json!("25:00")),
        ("at", json!("7:30")),
        ("at", Value::Null),
        ("on", json!("someday")),
        ("title", json!(" ")),
        ("title", json!("two\nlines")),
        ("text", json!(" ")),
    ] {
        assert_eq!(
            refused(&mut w, key, value.clone()).code,
            "usage",
            "{key} {value}"
        );
    }
    for every in ["0", "-1", "1.5", "525601"] {
        let args = json!({"title": "News", "text": "Read.", "every": every});
        let told = call(&mut w, "t", "routine add", args).unwrap_err();
        assert_eq!(told.code, "usage", "{every}");
    }
    for once in ["2020-01-01T07:30:00Z", "2999-01-01T07:30:00", "soon"] {
        let args = json!({"title": "News", "text": "Read.", "once": once});
        let told = call(&mut w, "t", "routine add", args).unwrap_err();
        assert_eq!(told.code, "usage", "{once}");
    }
    assert_eq!(w.waiting_routines().unwrap(), []);
    asked(
        &mut w,
        json!({"title": "Often", "text": "Read.", "every": "60"}),
    );
    asked(
        &mut w,
        json!({"title": "Once", "text": "Read.", "once": "2999-01-01T07:30:00+01:00"}),
    );
    let times: Vec<_> = w
        .waiting_routines()
        .unwrap()
        .into_iter()
        .map(|r| r.times)
        .collect();
    let once = RoutineTimes::Once {
        at: "2999-01-01T07:30:00+01:00".into(),
    };
    assert_eq!(times, [RoutineTimes::Every { minutes: 60 }, once]);
}

#[test]
fn a_chat_without_a_persistent_agent_has_no_routines() {
    let mut w = workspace();
    let profile = AgentProfileId::new(LIQUID_AI);
    let host = String::from("desk");
    let allow = Mutation::AllowAgentGrant {
        host,
        thread: "chat".into(),
        profile: profile.clone(),
        role: Template::CanManage.id(),
        area: None,
        expires: None,
    };
    apply(&mut w, allow).unwrap();
    let actor = w
        .agent_actor("desk", "chat", Some(&profile), &mut vec![])
        .unwrap();
    assert_eq!(
        w.cli(actor, "routine add", news()).unwrap_err().code,
        "refused"
    );
}

#[test]
fn a_declined_request_is_not_asked_again() {
    let mut w = agent();
    let id = asked(&mut w, news());
    w.decline_routine(&id).unwrap();
    assert_eq!(states(&mut w), ["declined"]);
    assert_eq!(w.begin_routine(&id), Err(Error::NotFound));
    let again = call(&mut w, "t", "routine add", news()).unwrap_err();
    assert_eq!(again.code, "denied");
    assert_eq!(w.waiting_routines().unwrap(), []);
}

#[test]
fn a_begun_request_ends_only_with_the_answer_of_its_host() {
    let mut w = agent();
    let id = asked(&mut w, news());
    assert_eq!(
        w.waiting_routines().unwrap()[0].state,
        RoutineState::Waiting
    );
    assert_eq!(w.begin_routine(&id).unwrap().id, id);
    assert_eq!(w.waiting_routines().unwrap()[0].state, RoutineState::Begun);
    assert_eq!(w.begin_routine(&id).unwrap().id, id);
    w.routine_added(&id).unwrap();
    assert_eq!(states(&mut w), ["added"]);
    assert_eq!(w.waiting_routines().unwrap(), []);
    assert_eq!(w.begin_routine(&id), Err(Error::NotFound));

    let id = asked(
        &mut w,
        json!({"title": "Often", "text": "Read.", "every": "60"}),
    );
    w.begin_routine(&id).unwrap();
    let (host, thread) = ("desk".into(), "t".into());
    apply(&mut w, Mutation::RevokeAgentGrant { host, thread }).unwrap();
    assert_eq!(
        w.waiting_routines().unwrap().len(),
        1,
        "it may exist on the host"
    );
    w.routine_not_added(&id).unwrap();
    assert_eq!(w.waiting_routines().unwrap(), []);
}

#[test]
fn a_request_left_as_it_is_ends_only_after_an_add_was_tried() {
    let mut w = agent();
    let id = asked(&mut w, news());
    assert!(w.leave_routine(&id).is_err());
    assert_eq!(w.routine_prepared(&id), Err(Error::NotFound));
    w.begin_routine(&id).unwrap();
    w.routine_prepared(&id).unwrap();
    assert_eq!(w.begin_routine(&id).unwrap().state, RoutineState::Sent);
    w.decline_routine(&id).unwrap();
    assert_eq!(states(&mut w), ["declined"]);
    assert_eq!(w.waiting_routines().unwrap().len(), 1, "it may exist");
    assert!(w.begin_routine(&id).is_err());
    let again = call(&mut w, "t", "routine add", news()).unwrap_err();
    assert_eq!(again.code, "denied");
    w.leave_routine(&id).unwrap();
    assert_eq!(states(&mut w), ["declined"]);
    assert_eq!(w.waiting_routines().unwrap(), []);
    assert_eq!(w.begin_routine(&id), Err(Error::NotFound));
    let again = call(&mut w, "t", "routine add", news()).unwrap_err();
    assert_eq!(
        again.code, "denied",
        "closing it does not take the refusal back"
    );

    let titled = |title: &str| json!({"title": title, "text": "Read.", "every": "60"});
    let kept = asked(&mut w, titled("Kept"));
    w.begin_routine(&kept).unwrap();
    w.leave_routine(&kept).unwrap();
    assert!(states(&mut w).contains(&"closed".into()));
    let next = asked(&mut w, titled("Kept"));
    assert_ne!(next, kept);
    w.decline_routine(&next).unwrap();
    let again = call(&mut w, "t", "routine add", titled("Kept")).unwrap_err();
    assert_eq!(again.code, "denied");
}

#[test]
fn a_thread_has_a_limit_of_waiting_requests_that_decided_ones_do_not_fill() {
    let mut w = agent();
    let ask = |w: &mut Workspace, at: usize| {
        let args = json!({"title": format!("News {at}"), "text": "Read.", "every": "60"});
        call(w, "t", "routine add", args)
    };
    for at in 0..MAX_ROUTINE_REQUESTS {
        ask(&mut w, at).unwrap();
    }
    let full = ask(&mut w, MAX_ROUTINE_REQUESTS).unwrap_err();
    assert_eq!(
        (&*full.code, full.limit),
        ("limit", Some(MAX_ROUTINE_REQUESTS as u64))
    );
    let first = w.waiting_routines().unwrap().remove(0);
    assert_eq!(first.title, "News 0");
    w.decline_routine(&first.id).unwrap();
    ask(&mut w, MAX_ROUTINE_REQUESTS).unwrap();
    for request in w.waiting_routines().unwrap() {
        w.decline_routine(&request.id).unwrap();
    }
    ask(&mut w, 1_000).unwrap();
    assert_eq!(
        states(&mut w).len(),
        MAX_ROUTINE_REQUESTS + 2,
        "none is dropped"
    );
}

#[test]
fn a_thread_switch_expires_only_its_waiting_requests_without_an_add_attempt() {
    let mut w = agent();
    allow_grant(&mut w, "next", Template::CanView, None, None);
    let titled = |title: &str| json!({"title": title, "text": "Read.", "every": "60"});
    let [waiting, retried, dropped, declined] =
        ["Waiting", "Retried", "Dropped", "Declined"].map(|title| asked(&mut w, titled(title)));
    call(&mut w, "next", "routine add", titled("Next")).unwrap();
    w.begin_routine(&retried).unwrap();
    w.begin_routine(&dropped).unwrap();
    w.decline_routine(&declined).unwrap();
    let earlier = ["t".to_owned()];

    assert_eq!(w.expire_routines("elsewhere", &earlier), Ok(vec![]));
    assert_eq!(w.expire_routines("desk", &[]), Ok(vec![]));
    let (host, thread) = ("desk".into(), "t".into());
    apply(&mut w, Mutation::RevokeAgentGrant { host, thread }).unwrap();
    assert_eq!(
        w.expire_routines("desk", &earlier),
        Ok(vec![waiting.clone()]),
        "also one whose access ended"
    );
    assert_eq!(w.expire_routines("desk", &earlier), Ok(vec![]));

    allow_grant(&mut w, "t", Template::CanView, None, None);
    assert_eq!(
        states(&mut w),
        ["expired", "waiting", "waiting", "declined"]
    );
    let left = w.waiting_routines().unwrap();
    let left: Vec<_> = left.iter().map(|left| (&*left.title, left.state)).collect();
    assert_eq!(
        left,
        [
            ("Retried", RoutineState::Begun),
            ("Dropped", RoutineState::Begun),
            ("Next", RoutineState::Waiting),
        ]
    );
    assert_eq!(w.begin_routine(&waiting), Err(Error::NotFound));
    assert_eq!(w.decline_routine(&waiting), Err(Error::NotFound));
    w.routine_added(&retried).unwrap();
    w.routine_not_added(&dropped).unwrap();
}

#[test]
fn a_one_time_request_whose_time_passed_can_only_be_declined() {
    let mut w = agent();
    let soon = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(1);
    let once = soon.to_string();
    let args = json!({"title": "Once", "text": "Read.", "once": once});
    let id = asked(&mut w, args);
    let request = w.open_routine(&id).unwrap();
    assert_eq!(w.routine_bar(&request), Ok(None));
    liquid_core::passed::set(3_600_001);
    assert_eq!(w.routine_bar(&request), Ok(Some(RoutineBar::TimePassed)));
    assert!(w.begin_routine(&id).is_err());
    assert_eq!(w.waiting_routines().unwrap(), [request]);
    w.decline_routine(&id).unwrap();
}

fn titled(title: &str) -> Value {
    json!({"title": title, "text": "Read.", "every": "60"})
}

fn filled(w: &mut Workspace, settle: impl Fn(&mut Workspace, usize, &str)) {
    let mut at = 0;
    for thread in 0..100 {
        let thread = format!("t{thread}");
        allow_grant(w, &thread, Template::CanView, None, None);
        for title in 0..MAX_ROUTINE_REQUESTS {
            at += 1;
            liquid_core::passed::set(at);
            let told = call(w, &thread, "routine add", titled(&title.to_string())).unwrap();
            settle(w, title, told["routine"].as_str().unwrap());
        }
    }
}

#[test]
fn a_full_store_drops_only_the_oldest_settled_request_and_still_refuses_a_declined_one() {
    let mut w = workspace();
    filled(&mut w, |w, title, id| match title {
        0 => {}
        1 => {
            w.begin_routine(id).unwrap();
            w.routine_added(id).unwrap();
        }
        2 => drop(w.begin_routine(id).unwrap()),
        3 => {
            w.begin_routine(id).unwrap();
            w.decline_routine(id).unwrap();
            w.leave_routine(id).unwrap();
        }
        _ => drop(w.decline_routine(id).unwrap()),
    });
    let titles = |w: &mut Workspace, thread: &str| -> Vec<String> {
        let told = call(w, thread, "routines", json!({})).unwrap();
        let listed = told["routines"].as_array().unwrap().iter();
        listed
            .map(|told| told["title"].as_str().unwrap().to_owned())
            .collect()
    };
    let open = w.waiting_routines().unwrap();
    assert_eq!(open.len(), 200);
    assert_eq!(titles(&mut w, "t0").len(), MAX_ROUTINE_REQUESTS);
    for more in 0..3 {
        call(
            &mut w,
            "t99",
            "routine add",
            titled(&format!("More {more}")),
        )
        .unwrap();
    }
    assert_eq!(
        titles(&mut w, "t0"),
        ["0", "2", "5", "6", "7", "8", "9"],
        "the three oldest settled ones are gone"
    );
    assert_eq!(titles(&mut w, "t1").len(), MAX_ROUTINE_REQUESTS);
    assert_eq!(w.waiting_routines().unwrap()[..200], open);
    for declined in ["3", "4", "5"] {
        let again = call(&mut w, "t0", "routine add", titled(declined)).unwrap_err();
        assert_eq!(again.code, "denied", "{declined}");
    }
    call(&mut w, "t1", "routine add", titled("Its own")).unwrap();
    let mut other = titled("3");
    other["text"] = json!("Something else.");
    call(&mut w, "t0", "routine add", other).unwrap();
}

#[test]
fn a_store_full_of_open_requests_refuses_another_and_drops_none() {
    let mut w = workspace();
    filled(&mut w, |w, title, id| {
        if title % 2 == 0 {
            w.begin_routine(id).unwrap();
        }
    });
    let open = w.waiting_routines().unwrap();
    assert_eq!(open.len(), 1_000);
    allow_grant(&mut w, "late", Template::CanView, None, None);
    let full = call(&mut w, "late", "routine add", news()).unwrap_err();
    assert_eq!((&*full.code, full.limit), ("limit", Some(1_000)));
    assert_eq!(w.waiting_routines().unwrap(), open);
    w.decline_routine(&open[1].id).unwrap();
    call(&mut w, "late", "routine add", news()).unwrap();
}

#[test]
fn a_request_is_checked_again_directly_before_it_is_sent() {
    let mut w = agent();
    let args = |title: &str| json!({"title": title, "text": "Read.", "every": "60"});
    let [declined, revoked] = ["Declined", "Revoked"].map(|title| {
        let id = asked(&mut w, args(title));
        w.begin_routine(&id).unwrap();
        id
    });
    w.decline_routine(&declined).unwrap();
    assert!(w.routine_prepared(&declined).is_err());
    let (host, thread) = ("desk".into(), "t".into());
    apply(&mut w, Mutation::RevokeAgentGrant { host, thread }).unwrap();
    assert_eq!(w.routine_prepared(&revoked), Err(Error::NoGrant));
    let states: Vec<_> = w.waiting_routines().unwrap();
    assert!(states.iter().all(|it| it.state == RoutineState::Begun));
}

#[test]
fn a_decline_during_an_add_is_never_settled_as_added() {
    let mut w = agent();
    let id = asked(&mut w, news());
    w.begin_routine(&id).unwrap();
    w.routine_prepared(&id).unwrap();
    assert!(w.decline_routine(&id).unwrap().declined);
    assert_eq!(w.routine_added(&id).unwrap().state, RoutineState::Sent);
    assert_eq!(states(&mut w), ["declined"]);
    assert_eq!(w.waiting_routines().unwrap().len(), 1);
}
