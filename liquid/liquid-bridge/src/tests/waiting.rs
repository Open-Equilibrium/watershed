use std::time::{Duration, Instant};

use crate::linked::Limits;
use crate::waiting::{Awaited, Waiting};

const SECOND: Duration = Duration::from_secs(1);

fn proposal(thread: usize) -> Awaited {
    Awaited::Proposal {
        thread: thread.to_string(),
        id: "p".into(),
    }
}

#[test]
fn a_pause_counts_those_who_still_ask() {
    let waiting = Waiting::new(SECOND);
    let start = Instant::now();
    assert_eq!(waiting.again(proposal(1), start), 1_000);
    assert_eq!(waiting.again(proposal(1), start), 1_000, "it is the same");
    assert_eq!(waiting.again(proposal(2), start), 2_000);
    assert_eq!(waiting.again(proposal(3), start), 3_000);
    waiting.ended(&proposal(3));
    assert_eq!(waiting.again(proposal(2), start + SECOND * 5), 2_000);
    assert_eq!(waiting.again(proposal(2), start + SECOND * 6), 1_000);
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
                let pause = limits.waiting.again(proposal(at), now);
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
