use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use meta_harness_core::{
    ModelChoice, NewAgent, NewRoutine, Permissions, Schedule, ScheduleKind, remote, rfc3339_millis,
};

use crate::{USAGE, print};

const MINUTE_MS: u64 = 60_000;

pub async fn agent(host: &remote::Host, args: &[&str]) -> Result<(), String> {
    match args {
        ["list"] => print(&host.agents().await?),
        ["create", name, rest @ ..] => {
            let agent = host.agent_create(new_agent(name, rest)?).await?;
            println!(
                "Created agent {}; its memory folder is {}.",
                agent.name,
                agent.memory.display()
            );
            Ok(())
        }
        ["remove", name] => {
            let memory = host.agent_remove(name).await?;
            println!(
                "Removed agent {name} and its routines; its memory stays in {}.",
                memory.display()
            );
            Ok(())
        }
        ["routines", name] => print(&host.agent_routines(name).await?),
        ["routine", "add", name, rest @ ..] => {
            let added = host.agent_routine_add(name, routine(rest)?).await?;
            match added.webhook {
                Some(webhook) => {
                    println!("Added routine {}; its webhook is {}.", added.id, &*webhook)
                }
                None => println!("Added routine {}.", added.id),
            }
            Ok(())
        }
        ["routine", "remove", name, id] => {
            host.agent_routine_remove(name, id).await?;
            println!("Removed routine {id}.");
            Ok(())
        }
        _ => Err(format!("unknown agent command\n{USAGE}")),
    }
}

fn new_agent(name: &str, mut args: &[&str]) -> Result<NewAgent, String> {
    let (mut root, mut model, mut permissions, mut instructions) =
        (None, None, Permissions::Supervised, String::new());
    while let [flag, value, rest @ ..] = args {
        match *flag {
            "--project" => {
                let path = std::fs::canonicalize(Path::new(value))
                    .map_err(|e| format!("The project {value} is not readable: {e}"))?;
                if !path.is_dir() {
                    return Err(format!("The project {value} is not a folder."));
                }
                root = Some(path.into_os_string().into_string().map_err(|_| {
                    format!(
                        "The project {value} resolves to a path that is not valid UTF-8; use a \
                         folder whose real path is UTF-8."
                    )
                })?);
            }
            "--model" => {
                let (instance, model_id) = value.split_once('/').ok_or_else(|| {
                    format!("{value:?} is no INSTANCE/MODEL, such as codex/gpt-6.1.")
                })?;
                model = Some(ModelChoice {
                    instance: instance.to_owned(),
                    model: model_id.to_owned(),
                    options: Vec::new(),
                });
            }
            "--permissions" => {
                permissions = Permissions::from_mode(value).ok_or_else(|| {
                    format!(
                        "{value:?} is no permission mode: approval-required, auto-accept-edits, \
                         auto or full-access."
                    )
                })?;
            }
            "--instructions" => (*value).clone_into(&mut instructions),
            _ => return Err(format!("meta agent create does not take {flag}\n{USAGE}")),
        }
        args = rest;
    }
    if let [flag] = args {
        return Err(match *flag {
            "--project" | "--model" | "--permissions" | "--instructions" => {
                format!("meta agent create misses a value after {flag}")
            }
            _ => format!("meta agent create does not take {flag}\n{USAGE}"),
        });
    }
    Ok(NewAgent {
        name: Some(name.to_owned()),
        root: root.ok_or("meta agent create needs --project PATH")?,
        model: model.ok_or("meta agent create needs --model INSTANCE/MODEL")?,
        permissions,
        instructions,
        request: None,
        thread: None,
        set: Default::default(),
    })
}

fn routine(mut args: &[&str]) -> Result<NewRoutine, String> {
    let (mut schedule, mut prompt, mut title, mut days) = (None, None, None, Vec::new());
    while !args.is_empty() {
        args = match args {
            ["--webhook", rest @ ..] => {
                choose(&mut schedule, blank(ScheduleKind::Webhook))?;
                rest
            }
            ["--every", every, rest @ ..] => {
                let every_ms = Some(duration(every)?);
                choose(
                    &mut schedule,
                    Schedule {
                        every_ms,
                        ..blank(ScheduleKind::Interval)
                    },
                )?;
                rest
            }
            ["--at", time, rest @ ..] => {
                time_of_day(time)?;
                choose(
                    &mut schedule,
                    Schedule {
                        time_of_day: Some((*time).to_owned()),
                        ..blank(ScheduleKind::FixedTime)
                    },
                )?;
                rest
            }
            ["--once", at, rest @ ..] => {
                future_instant(at)?;
                choose(
                    &mut schedule,
                    Schedule {
                        run_at: Some((*at).to_owned()),
                        ..blank(ScheduleKind::Once)
                    },
                )?;
                rest
            }
            ["--days", list, rest @ ..] => {
                days = weekdays(list)?;
                rest
            }
            ["--prompt", text, rest @ ..] => {
                prompt = Some((*text).to_owned());
                rest
            }
            ["--title", text, rest @ ..] => {
                title = Some((*text).to_owned());
                rest
            }
            [flag, ..] => {
                return Err(format!(
                    "meta agent routine add does not take {flag}\n{USAGE}"
                ));
            }
            [] => unreachable!("the loop stops on no arguments"),
        };
    }
    let mut schedule =
        schedule.ok_or("meta agent routine add needs --every, --at, --once or --webhook")?;
    if !days.is_empty() {
        if schedule.kind != ScheduleKind::FixedTime {
            return Err("--days goes only with --at".to_owned());
        }
        schedule.weekdays = days;
    }
    let prompt = prompt
        .filter(|text| !text.trim().is_empty())
        .ok_or("meta agent routine add needs a non-empty --prompt TEXT")?;
    Ok(NewRoutine {
        id: None,
        title: title.unwrap_or_else(|| {
            prompt
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(80)
                .collect()
        }),
        prompt,
        schedule,
        delivery: Default::default(),
    })
}

fn choose(slot: &mut Option<Schedule>, schedule: Schedule) -> Result<(), String> {
    if slot.is_some() {
        return Err(
            "meta agent routine add takes one of --every, --at, --once or --webhook".to_owned(),
        );
    }
    *slot = Some(schedule);
    Ok(())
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
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        });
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
            ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]
                .iter()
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
    use meta_harness_core::{Permissions, ScheduleKind};

    use super::{new_agent, routine};

    #[test]
    fn an_agent_needs_a_project_and_a_model_and_asks_for_approval_by_default() {
        let project = std::env::temp_dir();
        let project = project.to_str().unwrap();
        let agent = new_agent("bot", &["--project", project, "--model", "codex/gpt-6.1"]).unwrap();
        assert_eq!(agent.permissions, Permissions::Supervised);
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        for wrong in [
            &["--model", "codex/gpt-6.1"][..],
            &["--project", project, "--model", "gpt"],
            &["--project", file, "--model", "codex/gpt-6.1"],
            &["--project"],
            &[
                "--project",
                "/nonexistent-folder",
                "--model",
                "codex/gpt-6.1",
            ],
            &[
                "--project",
                project,
                "--model",
                "codex/gpt-6.1",
                "--permissions",
                "root",
            ],
            &["--bogus"],
        ] {
            assert!(new_agent("bot", wrong).is_err(), "{wrong:?}");
        }
        for (flag, diagnostic) in [
            (
                "--project",
                "meta agent create misses a value after --project",
            ),
            ("--bogus", "meta agent create does not take --bogus"),
        ] {
            let error = new_agent("bot", &[flag]).unwrap_err();
            assert!(error.starts_with(diagnostic), "{error}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_project_whose_real_path_is_not_utf8_is_refused() {
        let dir = crate::testing::Dir::new();
        let odd = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"odd-\xff");
        std::fs::create_dir(dir.join(odd)).unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(dir.join(odd), &link).unwrap();
        let args = [
            "--project",
            link.to_str().unwrap(),
            "--model",
            "codex/gpt-6.1",
        ];
        let error = new_agent("bot", &args).unwrap_err();
        assert!(error.contains("UTF-8"), "{error}");
    }

    #[test]
    fn a_routine_takes_one_valid_schedule_and_a_prompt() {
        let at = routine(&["--at", "07:30", "--days", "mon,fri", "--prompt", "Plan."]).unwrap();
        assert_eq!(
            (at.schedule.kind, at.schedule.weekdays),
            (ScheduleKind::FixedTime, vec![1, 5])
        );
        let once = routine(&["--once", "2999-12-01T07:30:00+01:00", "--prompt", "Once."]).unwrap();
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
            &["--bogus"],
        ] {
            assert!(routine(wrong).is_err(), "{wrong:?}");
        }
    }
}
