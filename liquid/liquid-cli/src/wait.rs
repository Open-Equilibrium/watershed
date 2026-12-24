use std::hash::{BuildHasher, RandomState};
use std::time::{Duration, Instant};

use liquid_channel::{Failure, Request, Response, Waits};
use serde_json::Value;

use crate::protocol;

const LONGEST: Duration = Duration::from_secs(100);
const PAUSE: Duration = Duration::from_secs(1);
const HICCUP: Duration = Duration::from_secs(10);
const LATER: &str = "The request waits there; run the command again once the person allowed it.";

pub(super) fn longest() -> Duration {
    let given = std::env::var("LIQ_WAIT").ok();
    let seconds = given.and_then(|text| text.parse().ok());
    seconds.map_or(LONGEST, |seconds| Duration::from_secs(seconds).min(LONGEST))
}

pub(super) fn answered(
    mut request: Request,
    longest: Duration,
    attempt: impl Fn(Request) -> Result<Response, Failure>,
) -> Result<Response, Failure> {
    if longest.is_zero() {
        return attempt(request);
    }
    let until = Instant::now() + longest;
    let awaits = request.command == "proposals" && request.args["wait"].is_string();
    let (mut undecided, mut again, mut since) = (None, None, None);
    request.waits = Some(Waits::Grant);
    loop {
        match told(attempt(request.clone())) {
            Ok(answer) if !awaits => return Ok(answer),
            Ok(mut answer) => {
                again = proposal_waits(&mut answer);
                if again.is_none() || Instant::now() >= until {
                    return Ok(answer);
                }
                request.waits = Some(Waits::Proposal);
                undecided = Some(answer);
                since = None;
            }
            Err(failure) if failure.code == "no_grant" && undecided.is_none() => {
                allowed(&request.thread, until, failure.again)?;
                since = None;
                continue;
            }
            Err(failure) if failure.code == "busy" => match undecided {
                Some(answer) if Instant::now() >= until => return Ok(answer),
                Some(_) => {}
                None if passes(&mut since) => {}
                None => return Err(failure),
            },
            Err(failure) if undecided.is_some() && unheard(&failure) && passes(&mut since) => {}
            Err(failure) => return Err(failure),
        }
        rest(again, until);
    }
}

fn told(answer: Result<Response, Failure>) -> Result<Response, Failure> {
    let mut answer = answer?;
    answer.error.take().map_or(Ok(answer), Err)
}

fn proposal_waits(answer: &mut Response) -> Option<Duration> {
    let result = answer.result.as_mut()?.as_object_mut()?;
    let waits = result.get("state")? == "waiting";
    let again = result.remove("again").as_ref().and_then(Value::as_u64);
    waits.then(|| again.map_or(PAUSE, Duration::from_millis))
}

fn allowed(thread: &str, until: Instant, again: Option<u64>) -> Result<(), Failure> {
    let mut pause = again.map(Duration::from_millis);
    let mut since = None;
    loop {
        rest(pause, until);
        let last = Instant::now() >= until;
        let asked = protocol::send(Request {
            thread: thread.to_owned(),
            command: "status".into(),
            args: Value::Null,
            waits: (!last).then_some(Waits::Grant),
        });
        let Err(mut failure) = told(asked.and_then(|mut asked| asked.response())) else {
            return Ok(());
        };
        pause = match failure.code.as_str() {
            "no_grant" if last => {
                failure.error = format!("{} {LATER}", failure.error);
                return Err(failure);
            }
            "no_grant" => {
                since = None;
                failure.again.map(Duration::from_millis)
            }
            "busy" if Instant::now() < until + HICCUP => None,
            _ if unheard(&failure) && passes(&mut since) => None,
            _ => return Err(failure),
        };
    }
}

fn unheard(failure: &Failure) -> bool {
    let codes = ["closed", "stopped", "not_running", "failed", "unanswered"];
    codes.contains(&failure.code.as_str())
}

fn passes(since: &mut Option<Instant>) -> bool {
    since.get_or_insert_with(Instant::now).elapsed() < HICCUP
}

fn rest(again: Option<Duration>, until: Instant) {
    let pause = again.unwrap_or(PAUSE).max(PAUSE);
    let apart = RandomState::new().hash_one(until) % 250;
    let pause = pause + pause.mul_f64(apart as f64 / 1000.);
    let left = until.saturating_duration_since(Instant::now());
    std::thread::sleep(match left.is_zero() {
        true => pause,
        false => pause.min(left),
    });
}
