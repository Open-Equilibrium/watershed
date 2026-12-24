use std::time::{Duration, Instant};

use crate::linked::Limits;
use crate::waiting::{Awaited, Waiting};

const SECOND: Duration = Duration::from_secs(1);

fn grant(thread: &str) -> Awaited {
    Awaited::Grant {
        thread: thread.into(),
    }
}

fn proposal(thread: usize) -> Awaited {
    Awaited::Proposal {
        thread: thread.to_string(),
        id: "p".into(),
    }
}

#[test]
fn a_request_is_given_up_once_its_command_asks_no_more() {
    let waiting = Waiting::new(SECOND / 10);
    let start = Instant::now();
    let after = |seconds: u32| start + SECOND * seconds;
    let given_up = |at: u32| waiting.given_up(after(at));
    assert_eq!(waiting.again(grant("kept"), false, start), 1_000);
    assert!(!waiting.holds_requests(), "it was there before");
    assert_eq!(waiting.again(grant("asks"), true, start), 1_000);
    assert!(waiting.holds_requests());
    waiting.again(grant("asks"), false, after(4));
    assert!(given_up(9).is_empty());
    assert_eq!(given_up(10), ["asks"]);

    let asking = waiting.hears(grant("asks"));
    assert!(given_up(60).is_empty(), "it is being answered");
    drop(asking);
    waiting.turned_away(after(60));
    assert!(given_up(64).is_empty(), "it may be who found no place");
    assert_eq!(given_up(65), ["asks"]);
    waiting.ended(&grant("asks"));
    assert!(given_up(65).is_empty() && !waiting.holds_requests());
}

#[test]
fn those_who_wait_over_a_pairing_leave_half_of_its_calls_to_the_others() {
    let limits = Limits::new();
    let start = Instant::now();
    let mut next = [start; 20];
    let mut longest = Duration::ZERO;
    let mut most = 0;
    for tick in 0..3_000 {
        let now = start + SECOND * tick / 10;
        for (at, due) in next.iter_mut().enumerate() {
            if *due <= now {
                limits.admit(|| now).unwrap();
                let pause = limits.waiting.again(proposal(at), false, now);
                let pause = Duration::from_millis(pause);
                longest = longest.max(pause);
                *due = now + pause;
            }
        }
        if tick > 600 {
            most = most.max(limits.recent.lock().unwrap().len());
        }
    }
    assert_eq!(longest, SECOND * 20);
    assert!((50..=61).contains(&most), "{most}");
}
