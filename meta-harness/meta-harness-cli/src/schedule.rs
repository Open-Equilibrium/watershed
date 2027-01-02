use std::time::{SystemTime, UNIX_EPOCH};

use meta_harness_core::{
    Automation, Delivery, NewRoutine, Schedule, ScheduleKind, ScheduledTask, Secret, TaskChange,
    TaskEdit, remote, rfc3339_millis, visible_lines, visible_name,
};
use serde_json::{Value, json};

use crate::args::{Given, given};
use crate::sessions::Refused;
use crate::{USAGE, pretty};

const MINUTE_MS: u64 = 60_000;
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
const EDITED: [&str; 7] = [
    "--every",
    "--at",
    "--days",
    "--once",
    "--prompt",
    "--title",
    "--delivery",
];

pub(crate) async fn schedule(host: &remote::Host, args: &[&str]) -> Result<String, Refused> {
    match args {
        ["list", rest @ ..] => Ok(list(host, rest).await?),
        ["add", rest @ ..] => {
            let given = edited("meta schedule add", rest)?;
            let [agent] = given.words("needs the name of a persistent agent")?;
            let routine = routine(&given)?;
            let id = routine.id.clone().expect("assigned before sending");
            let added = host
                .agent_routine_add(agent, routine)
                .await
                .map_err(|error| Refused::uncertain(error, &id, "meta schedule list"))?;
            Ok(told(&given, &added.id, added.webhook, "Added")?)
        }
        ["edit", rest @ ..] => {
            let given = edited("meta schedule edit", rest)?;
            let task = listed(host, &given).await?;
            let edit = TaskChange::Edit(Box::new(edit(&given, Some(&task.schedule))?));
            change(host, &given, &task, edit, "Changed").await
        }
        [verb @ ("pause" | "resume" | "run" | "remove"), rest @ ..] => {
            let (command, how, done) = match *verb {
                "pause" => ("meta schedule pause", TaskChange::Enabled(false), "Paused"),
                "resume" => ("meta schedule resume", TaskChange::Enabled(true), "Resumed"),
                "run" => ("meta schedule run", TaskChange::RunNow, "Started"),
                _ => ("meta schedule remove", TaskChange::Delete, "Removed"),
            };
            let given = given(command, rest, &[], &["--json"])?;
            let task = listed(host, &given).await?;
            change(host, &given, &task, how, done).await
        }
        _ => Err(format!("unknown schedule command\n{USAGE}").into()),
    }
}

fn edited<'a>(command: &'static str, args: &[&'a str]) -> Result<Given<'a>, String> {
    given(command, args, &EDITED, &["--webhook", "--json"])
}

async fn listed(host: &remote::Host, given: &Given<'_>) -> Result<Automation, String> {
    let [id] = given.words("needs the ID of a scheduled task")?;
    let tasks = host.watch_scheduled_tasks().await?.current().tasks;
    let task = tasks.into_iter().find(|task| task.automation.id == id);
    task.map(|task| task.automation).ok_or_else(|| {
        format!("This host has no scheduled task {id:?}; meta schedule list prints them.")
    })
}

async fn change(
    host: &remote::Host,
    given: &Given<'_>,
    task: &Automation,
    change: TaskChange,
    done: &str,
) -> Result<String, Refused> {
    let run = matches!(change, TaskChange::RunNow);
    let webhook = host
        .change_task(&task.id, &task.created_at, change)
        .await
        .map_err(|error| {
            if run {
                Refused::uncertain(error, &task.id, "meta schedule list")
            } else {
                error.into()
            }
        })?;
    Ok(told(given, &task.id, webhook, done)?)
}

fn told(
    given: &Given<'_>,
    id: &str,
    webhook: Option<Secret>,
    done: &str,
) -> Result<String, String> {
    if given.is("--json") {
        return pretty(&json!({"task": id, "webhook": webhook}));
    }
    Ok(match webhook {
        Some(webhook) => format!("{done} {id}; its webhook is {}.", &*webhook),
        None => format!("{done} {id}."),
    })
}

async fn list(host: &remote::Host, args: &[&str]) -> Result<String, String> {
    let given = given("meta schedule list", args, &[], &["--json"])?;
    let [] = given.words("takes no name")?;
    let (tasks, agents) = tokio::try_join!(host.watch_scheduled_tasks(), host.agents())?;
    let owner = |task: &ScheduledTask| {
        let thread = task.thread.as_ref()?;
        let agent = agents.iter().find(|agent| agent.thread == *thread)?;
        Some(agent.name.clone())
    };
    let tasks = tasks.current().tasks;
    if given.is("--json") {
        let listed = tasks.iter().map(|task| shape(task, owner(task)));
        return pretty(&listed.collect::<Result<Vec<_>, _>>()?);
    }
    let now = now_ms();
    let lines = tasks.iter().map(|task| line(task, owner(task), now));
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

fn shape(task: &ScheduledTask, agent: Option<String>) -> Result<Value, String> {
    let mut shape = serde_json::to_value(&task.automation).map_err(|e| e.to_string())?;
    shape["prompt"] = json!(task.prompt);
    shape["thread"] = json!(task.thread);
    shape["agent"] = json!(agent);
    shape["failure"] = json!(task.failure);
    Ok(shape)
}

fn line(task: &ScheduledTask, agent: Option<String>, now: u64) -> String {
    let automation = &task.automation;
    let next = match automation.next_run_ms {
        _ if !automation.enabled => "paused".to_owned(),
        Some(at) => format!("next in {}", span(at.saturating_sub(now))),
        None => "no next run".to_owned(),
    };
    let mut line = format!(
        "{}  {}, {next}  {}",
        automation.id,
        when(&automation.schedule),
        visible_name(&automation.title)
    );
    if let Some(agent) = agent {
        line.push_str(&format!("  ({agent})"));
    }
    for problem in [&automation.blocked_by_policy, &task.failure]
        .into_iter()
        .flatten()
    {
        line.push_str(&format!("\n  {}", visible_lines(problem)));
    }
    line
}

fn when(schedule: &Schedule) -> String {
    let given = |text: &Option<String>| visible_name(text.as_deref().unwrap_or_default());
    match schedule.kind {
        ScheduleKind::Interval => format!("every {}", span(schedule.every_ms.unwrap_or_default())),
        ScheduleKind::FixedTime => {
            let days = schedule.weekdays.iter();
            let days = days.filter_map(|day| DAYS.get(usize::from(*day)).copied());
            let days = days.collect::<Vec<_>>().join(",");
            format!("at {} {days}", given(&schedule.time_of_day))
                .trim_end()
                .to_owned()
        }
        ScheduleKind::Once => format!("once {}", given(&schedule.run_at)),
        ScheduleKind::Webhook => "webhook".to_owned(),
    }
}

pub(crate) fn span(ms: u64) -> String {
    let minutes = ms.div_ceil(MINUTE_MS);
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    let parts = [(days, "d"), (hours, "h"), (minutes, "m")];
    let parts: Vec<_> = parts
        .iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, unit)| format!("{count}{unit}"))
        .collect();
    if parts.is_empty() {
        "0m".to_owned()
    } else {
        parts.join(" ")
    }
}

fn routine(given: &Given<'_>) -> Result<NewRoutine, String> {
    let edit = edit(given, None)?;
    let prompt = edit
        .prompt
        .ok_or("meta schedule add needs a non-empty --prompt TEXT")?;
    Ok(NewRoutine {
        id: Some(remote::fresh_id("task")),
        schedule: edit
            .schedule
            .ok_or("meta schedule add needs --every, --at, --once or --webhook")?,
        title: edit.title.unwrap_or_else(|| {
            let mut lines = prompt.lines().map(str::trim);
            let first = lines.find(|line| !line.is_empty()).unwrap_or_default();
            first.chars().take(80).collect()
        }),
        prompt,
        delivery: edit.delivery.unwrap_or_default(),
    })
}

fn edit(given: &Given<'_>, now: Option<&Schedule>) -> Result<TaskEdit, String> {
    let filled = |flag: &str| match given.one(flag)? {
        Some(text) if text.trim().is_empty() => Err(format!("{flag} is empty.")),
        text => Ok(text.map(str::to_owned)),
    };
    let edit = TaskEdit {
        title: filled("--title")?,
        prompt: filled("--prompt")?,
        schedule: planned(given, now)?,
        delivery: given.one("--delivery")?.map(delivery).transpose()?,
        ..TaskEdit::default()
    };
    if edit == TaskEdit::default() {
        return Err(format!("There is nothing to save.\n{USAGE}"));
    }
    Ok(edit)
}

fn planned(given: &Given<'_>, now: Option<&Schedule>) -> Result<Option<Schedule>, String> {
    let mut found = Vec::new();
    if let Some(every) = given.one("--every")? {
        found.push(Schedule {
            every_ms: Some(duration(every)?),
            ..blank(ScheduleKind::Interval)
        });
    }
    let (time, days) = (given.one("--at")?, given.one("--days")?);
    if time.is_some() || days.is_some() {
        time.map(time_of_day).transpose()?;
        let mut planned = now
            .filter(|now| now.kind == ScheduleKind::FixedTime)
            .cloned()
            .unwrap_or_else(|| blank(ScheduleKind::FixedTime));
        planned.time_of_day = time.map(str::to_owned).or(planned.time_of_day);
        if planned.time_of_day.is_none() {
            return Err("--days goes only with --at".to_owned());
        }
        if let Some(days) = days {
            planned.weekdays = weekdays(days)?;
        }
        found.push(planned);
    }
    if let Some(at) = given.one("--once")? {
        future_instant(at)?;
        found.push(Schedule {
            run_at: Some(at.to_owned()),
            ..blank(ScheduleKind::Once)
        });
    }
    if given.is("--webhook") {
        found.push(blank(ScheduleKind::Webhook));
    }
    if found.len() > 1 {
        return Err("Choose one of --every, --at, --once or --webhook.".to_owned());
    }
    Ok(found.pop())
}

fn delivery(text: &str) -> Result<Delivery, String> {
    match text {
        "queue" => Ok(Delivery::Queue),
        "steer" => Ok(Delivery::SteerOrStart),
        _ => Err(format!("{text:?} is no delivery: queue or steer.")),
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

fn blank(kind: ScheduleKind) -> Schedule {
    Schedule {
        kind,
        every_ms: None,
        time_of_day: None,
        weekdays: Vec::new(),
        run_at: None,
    }
}

fn duration(text: &str) -> Result<u64, String> {
    let wrong = || format!("{text:?} is no duration such as 30m, 2h or 1d.");
    let (count, minutes) = [("m", 1), ("h", 60), ("d", 24 * 60)]
        .into_iter()
        .find_map(|(unit, minutes)| Some((text.strip_suffix(unit)?, minutes)))
        .ok_or_else(wrong)?;
    let count: u64 = count.parse().map_err(|_| wrong())?;
    count
        .checked_mul(minutes * MINUTE_MS)
        .filter(|ms| *ms >= MINUTE_MS)
        .ok_or_else(|| format!("{text:?} is shorter than a minute or too long."))
}

fn time_of_day(text: &str) -> Result<(), String> {
    let valid = |part: &str, below: u32| {
        part.len() <= 2
            && part.bytes().all(|b| b.is_ascii_digit())
            && part.parse::<u32>().is_ok_and(|n| n < below)
    };
    match text.split_once(':') {
        Some((hour, minute)) if valid(hour, 24) && minute.len() == 2 && valid(minute, 60) => Ok(()),
        _ => Err(format!(
            "{text:?} is no time of day such as 07:30, with hours 00 to 23 and minutes 00 to 59."
        )),
    }
}

fn future_instant(text: &str) -> Result<(), String> {
    let now = i64::try_from(now_ms()).unwrap_or(i64::MAX);
    match rfc3339_millis(text) {
        Some(at) if at > now => Ok(()),
        Some(_) => Err(format!("{text:?} is not later than now.")),
        None => Err(format!(
            "{text:?} is no date and time with an offset, such as 2026-12-01T07:30:00+01:00."
        )),
    }
}

fn weekdays(list: &str) -> Result<Vec<u8>, String> {
    list.split(',')
        .map(|day| {
            DAYS.iter()
                .position(|name| *name == day)
                .and_then(|index| u8::try_from(index).ok())
                .ok_or_else(|| {
                    format!("{day:?} is no weekday: sun, mon, tue, wed, thu, fri or sat.")
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use meta_harness_core::{Automation, RunStatus};

    use super::*;

    fn added(args: &[&str]) -> Result<NewRoutine, String> {
        routine(&edited("meta schedule add", args)?)
    }

    #[test]
    fn a_new_task_takes_one_valid_schedule_and_a_prompt() {
        let at = added(&["--at", "07:30", "--days", "mon,fri", "--prompt", "Plan."]).unwrap();
        assert!(at.id.is_some());
        assert_eq!(
            (at.schedule.kind, at.schedule.weekdays),
            (ScheduleKind::FixedTime, vec![1, 5])
        );
        let long = format!("\n \n  Read the feeds. {}\nThen plan.", "x".repeat(90));
        let titled = added(&["--every", "1h", "--prompt", &long]).unwrap();
        assert!(titled.title.starts_with("Read the feeds. x"));
        assert_eq!((titled.title.len(), &titled.prompt), (80, &long));
        let once = added(&["--once", "2999-12-01T07:30:00+01:00", "--prompt", "Once."]).unwrap();
        assert_eq!(
            once.schedule.run_at.as_deref(),
            Some("2999-12-01T07:30:00+01:00")
        );
        for wrong in [
            &["--prompt", "No schedule."][..],
            &["--every", "30s", "--prompt", "Too often."],
            &["--webhook", "--every", "30m", "--prompt", "Two."],
            &["--at", "7:60", "--prompt", "Late."],
            &["--once", "2000-01-01T00:00:00Z", "--prompt", "Past."],
            &["--once", "2999-02-29T07:30:00Z", "--prompt", "No day."],
            &["--once", "2999-12-01T07:30:00", "--prompt", "No offset."],
            &["--at", "07:30", "--days", "someday", "--prompt", "Plan."],
            &["--webhook", "--days", "mon", "--prompt", "Days need --at."],
            &["--every", "30m", "--prompt", " "],
            &["--every", "5ü", "--prompt", "Not a unit."],
            &["--every", "30m", "--prompt", "Plan.", "--delivery", "loud"],
            &["--bogus"],
        ] {
            assert!(added(wrong).is_err(), "{wrong:?}");
        }
    }
    #[test]
    fn an_edit_touches_only_what_it_names() {
        let read = |args: &[&str]| edit(&edited("meta schedule edit", args)?, None);
        let title = Some("Feeds".to_owned());
        let edit = TaskEdit {
            title,
            ..TaskEdit::default()
        };
        assert_eq!(read(&["t1", "--title", "Feeds"]), Ok(edit));
        assert!(read(&["t1"]).is_err() && read(&["t1", "--prompt", ""]).is_err());
    }

    #[test]
    fn a_listed_task_says_when_it_runs_and_what_went_wrong() {
        let mut task = ScheduledTask {
            automation: Automation {
                id: "t1".to_owned(),
                created_at: String::new(),
                title: "Feeds\u{202e}".to_owned(),
                schedule: Schedule {
                    time_of_day: Some("07:30".to_owned()),
                    weekdays: vec![1, 5],
                    ..blank(ScheduleKind::FixedTime)
                },
                enabled: true,
                runtime_mode: "auto".to_owned(),
                next_run_ms: Some(1_000 + 90 * MINUTE_MS),
                last_run: RunStatus::Failed,
                last_run_ms: Some(500),
                blocked_by_policy: None,
                delivery: None,
            },
            prompt: "Read.".to_owned(),
            thread: None,
            failure: Some("No network.".to_owned()),
            setup: None,
            webhook: None,
        };
        assert_eq!(
            line(&task, Some("bot".to_owned()), 1_000),
            "t1  at 07:30 mon,fri, next in 1h 30m  Feeds<U+202E>  (bot)\n  No network."
        );
        task.automation.enabled = false;
        assert!(line(&task, None, 0).contains(", paused  "));
        for (ms, text) in [(0, "0m"), (30_000, "1m"), (1_500 * MINUTE_MS, "1d 1h")] {
            assert_eq!(span(ms), text);
        }
    }
}
