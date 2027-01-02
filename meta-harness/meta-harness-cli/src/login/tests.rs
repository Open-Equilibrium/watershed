use super::*;
use std::time::Duration;

use crate::testing::{Dir, put, read};

fn plan(dir: &Path, home: &str) -> Plan {
    Plan::new(dir.join("A & B/$bin/meta"), dir.join(home), |name| {
        (name == "PATH").then(|| "/usr/bin:/Users/p/.local/bin".to_owned())
    })
    .unwrap()
}

fn active(arguments: String) -> Task {
    Task {
        arguments,
        active: true,
    }
}

impl Manager {
    pub(crate) fn existing_task(local: &Path, plan: &Plan) -> Self {
        Self::simulated_task(local, Some(plan)).0
    }

    pub(crate) fn simulated_task(
        local: &Path,
        plan: Option<&Plan>,
    ) -> (Self, impl Fn(Option<&Plan>) + use<>) {
        use std::sync::{Arc, Mutex};
        let live = Arc::new(Mutex::new(None));
        let query = live.clone();
        let manager = Self::task_scheduler(local, move || Ok(query.lock().unwrap().clone()));
        let register = move |plan: Option<&Plan>| {
            *live.lock().unwrap() = plan.map(|plan| active(task_arguments(plan)));
        };
        register(plan);
        if let Some(plan) = plan {
            put(&manager.file, manager.encode(&task_of(plan)));
        }
        (manager, register)
    }
}

fn attempt(
    manager: &Manager,
    plan: &Plan,
    mut run: impl FnMut(&Step) -> Result<(), String>,
) -> (Result<(), String>, Vec<String>) {
    let mut ran = Vec::new();
    let result = manager.install(plan, |step| {
        ran.push(format!("{} {}", step.program, step.args.join(" ")));
        run(step)
    });
    (result, ran)
}

#[test]
fn the_service_gets_absolute_folders_and_the_person_s_harness_logins() {
    let dir = Dir::new();
    let codex = dir.join("codex-work");
    let variables = |name: &str| match name {
        "PATH" => Some("/usr/bin:.::bin:/opt/homebrew/bin".to_owned()),
        "CODEX_HOME" => Some(codex.to_string_lossy().into_owned()),
        "CLAUDE_CONFIG_DIR" => Some("relative".to_owned()),
        _ => None,
    };
    let plan = Plan::new(dir.join("meta"), dir.join("data"), variables).unwrap();
    let names: Vec<_> = plan
        .environment
        .iter()
        .map(|(n, v)| format!("{n}={v}"))
        .collect();
    assert_eq!(
        names,
        [
            "PATH=/usr/bin:/opt/homebrew/bin".to_owned(),
            format!("META_HARNESS_HOME={}", dir.join("data").display()),
            format!("CODEX_HOME={}", codex.display()),
        ]
    );
    assert!(task_of(&plan).contains(&format!("--env \"CODEX_HOME={}\"", codex.display())));
    let passed = split_environment(&["serve", "--env", "CODEX_HOME=/a", "--env", "PATH=/x"]);
    assert_eq!(
        passed,
        (
            vec![("CODEX_HOME", "/a")],
            vec!["serve", "--env", "PATH=/x"]
        )
    );
    let spoken = ["sessions", "--", "--env", "PATH=/x"];
    let literal = ["sessions", "--", "--env", "CODEX_HOME=/a"];
    for args in [&spoken, &literal] {
        assert_eq!(split_environment(args), (vec![], args.to_vec()));
    }
    let broken = Plan::new(dir.join("meta"), dir.join("da\nta"), |_| None);
    assert!(broken.is_err_and(|e| e.contains("control character")));
}

#[test]
fn a_login_folder_that_t3_or_meta_harness_gave_an_agent_is_not_taken_for_the_person_s() {
    let dir = Dir::new();
    let shadow = dir.join(".t3/userdata/providers/codex/work/shadow");
    put(dir.join(".t3/userdata/statev2.sqlite"), "");
    let passed = |codex: &Path, claude: &Path| {
        let variables = |name: &str| match name {
            "CODEX_HOME" => Some(codex.to_string_lossy().into_owned()),
            "CLAUDE_CONFIG_DIR" => Some(claude.to_string_lossy().into_owned()),
            _ => None,
        };
        let plan = Plan::new(dir.join("meta"), dir.join("data"), variables).unwrap();
        let names = plan.environment.iter().map(|(name, _)| *name);
        names
            .filter(|name| PASSED.contains(name))
            .collect::<Vec<_>>()
    };
    let own = dir.join(".t3/claude-work");
    assert_eq!(passed(&shadow, &own), ["CLAUDE_CONFIG_DIR"]);
    put(dir.join("other/meta-harness.sqlite"), "");
    let other = dir.join("other/harness/instances/claude-work");
    assert_eq!(passed(&own, &other), ["CODEX_HOME"]);
    assert_eq!(
        passed(&own, &dir.join("data/harness/claude")),
        ["CODEX_HOME"]
    );
}

#[test]
fn every_service_file_names_its_data_folder_and_one_that_does_not_is_refused() {
    let dir = Dir::new();
    for (manager, odd) in [
        (Manager::launchd(&dir, 501), "data $ \"q\" 100% & <x>"),
        (
            Manager::systemd(&dir.join("config")),
            "data $ \"q\" 100% & <x>",
        ),
        (
            Manager::task_scheduler(&dir, || Ok(None)),
            "data 100% & <x>\\",
        ),
    ] {
        let escaped = plan(&dir, odd);
        assert_eq!(
            (manager.home_of)(&(manager.render)(&escaped)).map(PathBuf::from),
            Some(escaped.home),
            "{:?}",
            manager.file
        );
        let plan = plan(&dir, "data $ 100% & x");
        manager
            .install(&plan, |step| match step.args[0].as_str() {
                "print" => Err("Could not find service".to_owned()),
                _ => Ok(()),
            })
            .unwrap();
        assert_eq!(
            manager.recorded_home(&plan.program),
            Ok(Some(plan.home)),
            "{:?}",
            manager.file
        );
    }
    let systemd = Manager::systemd(&dir.join("config"));
    put(&systemd.file, "[Service]\nExecStart=/bin/meta serve\n");
    assert!(systemd.recorded_home(&dir.join("bin/meta")).is_err());
}

#[cfg(unix)]
#[test]
fn systemd_keeps_paths_literal_and_the_installation_recognizes_its_launcher() {
    let path = r#"/Ö $bin ${HOME} $$ %h 'x' "y" \bin"#;
    let quoted = r#"/Ö $bin ${HOME} $$ %%h 'x' \"y\" \\bin"#;
    let plan = Plan::new(path.into(), path.into(), |_| Some(path.to_owned())).unwrap();
    let unit = unit_of(&plan);
    assert!(unit.contains("StartLimitIntervalSec=0\n"));
    assert!(unit.contains("RestartSec=5\nRestartSteps=6\nRestartMaxDelaySec=300\n"));
    assert!(unit.lines().any(|line| line == "OOMPolicy=continue"));
    assert!(unit.contains(&format!(
        r#"ExecStart=:/bin/sh -c 'exec "$0" "$@"' "{quoted}" launch"#
    )));
    for name in [
        "PATH",
        "META_HARNESS_HOME",
        "CODEX_HOME",
        "CLAUDE_CONFIG_DIR",
    ] {
        assert!(unit.contains(&format!(r#"Environment="{name}={quoted}""#)));
    }
    for stream in ["Output", "Error"] {
        assert!(unit.contains(&format!("Standard{stream}=journal\n")));
    }
    assert_eq!(unit_home(&unit).as_deref(), Some(path));
    assert_eq!(service_program(&unit).as_deref(), Some(path));
    let old = r#"ExecStart="/opt/${HOME} $$ %%h/meta" launch"#;
    assert_eq!(
        service_program(old).as_deref(),
        Some("/opt/${HOME} $$ %h/meta")
    );
}

#[test]
fn each_login_service_starts_the_installed_program_with_its_data_folder() {
    let dir = Dir::new();
    let plan = plan(&dir, "data");
    let program = dir.join("A & B/$bin/meta").display().to_string();
    for (path, prefix) in [("/opt/100% ready/meta", ""), ("/A & B/${BIN} $$/meta", ":")] {
        let linux = Plan::new(path.into(), plan.home.clone(), |_| None).unwrap();
        let unit = unit_of(&linux);
        let escaped = path.replace('%', "%%");
        assert!(
            unit.contains(&format!(r#"ExecStart={prefix}"{escaped}" launch"#)),
            "{unit}"
        );
        assert!(unit.contains("\nType=exec\n"));
        assert_eq!(service_program(&unit).as_deref(), Some(path));
    }
    let program = program.replace('&', "&amp;");
    let arguments = format!(
        "<key>ProgramArguments</key>\n  <array>\n    <string>{program}</string>\n    \
         <string>launch</string>\n  </array>\n"
    );
    assert!(plist_of(&plan).contains(&arguments), "{}", plist_of(&plan));
    let action = format!(
        "<Command>conhost.exe</Command>\n      <Arguments>--headless \"{program}\" launch \
         --home \"{}\" --log \"{}\"</Arguments>\n",
        plan.home.display(),
        plan.home.join("service.log").display()
    );
    assert!(task_of(&plan).contains(&action), "{}", task_of(&plan));

    let task = Manager::existing_task(&dir, &plan);
    let xml = task.next.as_ref().unwrap().display().to_string();
    let mut ran = Vec::new();
    task.install(&plan, |step| {
        ran.push((step.program, step.args.clone()));
        Ok(())
    })
    .unwrap();
    let schtasks = |args: &[&str]| ("schtasks", args.iter().map(|a| (*a).to_owned()).collect());
    assert_eq!(
        ran,
        [
            schtasks(&["/End", "/TN", "Meta-Harness"]),
            schtasks(&["/Create", "/TN", "Meta-Harness", "/XML", &xml, "/F"]),
            schtasks(&["/Run", "/TN", "Meta-Harness"]),
        ]
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_launch_agent_is_bootstrapped_only_once_launchd_has_released_the_old_job() {
    let dir = Dir::new();
    let manager = Manager::launchd(&dir, 501);
    let mut checks = 0;
    let (result, ran) = attempt(&manager, &plan(&dir, "data"), |step| {
        match step.args[0].as_str() {
            "print" if checks < 3 => {
                checks += 1;
                Ok(())
            }
            "print" => Err("Could not find service".to_owned()),
            _ => Ok(()),
        }
    });
    result.unwrap();
    assert_eq!(ran.iter().filter(|c| c.contains("print")).count(), 4);
    let limit = Duration::from_millis(200);
    let never = step("sh", &["-c", "sleep 30"], true);
    let (unknown, ran) = attempt(&manager, &plan(&dir, "data"), |step| {
        match step.args[0].as_str() {
            "print" => crate::install::run_within(&never, limit),
            _ => Ok(()),
        }
    });
    let unknown = unknown.unwrap_err();
    assert!(
        unknown.contains("sh -c sleep 30 failed: it took longer"),
        "{unknown}"
    );
    assert_eq!(ran.iter().filter(|c| c.contains("print")).count(), 1);
    let fresh = Manager::launchd(&dir.join("fresh"), 501);
    let (stuck, ran) = attempt(&fresh, &plan(&dir, "data"), |_| Ok(()));
    assert!(stuck.unwrap_err().contains("has not stopped"));
    assert!(ran.iter().all(|command| !command.contains("bootstrap")));
}

#[cfg(target_os = "linux")]
#[test]
fn the_data_folder_is_private_before_the_first_start_and_a_failed_start_undoes_enable() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new();
    let manager = Manager::systemd(&dir.join("config"));
    let plan = plan(&dir, "data");
    let mut enabled = false;
    let result = manager.install(&plan, |step| {
        match step.args[1].as_str() {
            "enable" => enabled = true,
            "restart" => {
                let mode = plan.home.metadata().unwrap().permissions().mode();
                assert_eq!(mode & 0o777, 0o700);
                assert!(enabled);
                return Err("start failed".to_owned());
            }
            "disable" => {
                assert!(manager.file.exists());
                enabled = false;
            }
            _ => {}
        }
        Ok(())
    });
    assert!(result.unwrap_err().contains("start failed"));
    assert!(!enabled && !manager.file.exists());
}

#[test]
fn a_failed_replacement_restores_and_restarts_the_previous_service() {
    let dir = Dir::new();
    let manager = Manager::systemd(&dir.join("config"));
    let old = plan(&dir, "old");
    manager.install(&old, |_| Ok(())).unwrap();
    let mut restarts = 0;
    let (result, ran) = attempt(&manager, &plan(&dir, "new"), |step| {
        if step.args.iter().any(|arg| arg == "restart") {
            restarts += 1;
            return Err(format!("restart {restarts} failed"));
        }
        Ok(())
    });
    let message = result.unwrap_err();
    assert!(message.contains("restart 2 failed"), "{message}");
    assert!(
        ran.last()
            .unwrap()
            .ends_with("restart meta-harness.service")
    );
    assert_eq!(manager.recorded_home(&old.program), Ok(Some(old.home)));
}

#[test]
fn uninstall_keeps_the_service_file_unless_the_service_stopped_or_was_not_loaded() {
    let dir = Dir::new();
    let plan = plan(&dir, "data");
    let task = Manager::existing_task(&dir, &plan);
    let launcher = || Ok(plan.program.clone());
    let mut ran = Vec::new();
    let refused = task.uninstall(launcher, |step| {
        ran.push(step.args[0].clone());
        Err("Operation not permitted".to_owned())
    });
    assert!(refused.is_err());
    assert_eq!(ran, ["/End"]);
    assert!(task.file.exists());
    let not_running = "ERROR: The task is not currently running.";
    let saved = std::fs::read(&task.file).unwrap();
    let failed = task.uninstall(launcher, |_| Err(not_running.to_owned()));
    assert!(failed.unwrap_err().contains("still registered"));
    assert_eq!(std::fs::read(&task.file).unwrap(), saved);
    let args = task_arguments(&plan);
    let deleted = dir.join("deleted");
    let task = Manager::task_scheduler(&dir, move || {
        Ok((!deleted.exists()).then(|| active(args.clone())))
    });
    let warnings = task
        .uninstall(launcher, |step| {
            if step.args[0] == "/Delete" {
                put(dir.join("deleted"), "");
            }
            Err(not_running.to_owned())
        })
        .unwrap();
    assert_eq!(warnings, [not_running, not_running]);
    assert!(!task.file.exists());
    put(plan.home.join("meta-harness.sqlite"), "");
    let absent = Manager::task_scheduler(&dir, || Ok(None));
    assert!(
        absent
            .uninstall(launcher, |_| panic!("no task remains"))
            .is_ok()
    );
    assert!(plan.home.join("meta-harness.sqlite").exists());
    let mut ran = Vec::new();
    Manager::systemd(&dir.join("config"))
        .uninstall(
            || panic!("systemd does not use a task"),
            |step| {
                ran.push((step.program, step.args.join(" ")));
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(
        ran,
        [("systemctl", "--user stop meta-harness.service".to_owned())]
    );
    let manager = Manager::systemd(&dir.join("config"));
    for reason in [
        "Failed to connect to bus",
        "No such file or directory (os error 2)",
    ] {
        let warnings = manager
            .uninstall(launcher, |_| Err(reason.to_owned()))
            .unwrap();
        assert_eq!(warnings, [reason]);
    }
    assert!(
        manager
            .uninstall(launcher, |_| Err("Permission denied".into()))
            .is_err()
    );
    manager.install(&plan, |_| Ok(())).unwrap();
    assert!(
        manager
            .uninstall(launcher, |_| Err("Failed to connect to bus".into()))
            .is_err()
    );
    assert!(manager.file.exists());
    for failure in [
        "Boot-out failed: 3: No such process",
        "Boot-out failed: 113: Could not find specified service",
        "Unit x.service not loaded.",
        "ERROR: The system cannot find the file specified.",
    ] {
        assert!(not_loaded(failure), "{failure}");
    }
    assert!(!not_loaded(
        "Failed to disable unit: Unit file x.service does not exist."
    ));
}

#[test]
fn each_platform_places_its_service_file_where_its_manager_reads_it() {
    let home = || Some(PathBuf::from("/home/p"));
    let var = |name: &str| (name == "XDG_CONFIG_HOME").then(|| "relative".into());
    let linux = Manager::for_platform("linux", home(), None, var).unwrap();
    assert_eq!(
        linux.file,
        Path::new("/home/p/.config/systemd/user/meta-harness.service")
    );
    let folder = std::env::temp_dir().join("Local");
    let local = |name: &str| (name == "LOCALAPPDATA").then(|| folder.clone().into());
    let windows = Manager::for_platform("windows", home(), None, local).unwrap();
    assert!(windows.file.starts_with(folder.join("Meta-Harness")));
    assert!(Manager::for_platform("windows", home(), None, |_| None).is_err());
    assert!(Manager::for_platform("freebsd", home(), Some(1), |_| None).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let odd = PathBuf::from(std::ffi::OsStr::from_bytes(b"/data/\xff"));
        assert!(Plan::new(PathBuf::from("/bin/meta"), odd, |_| None).is_err());
    }
}

#[test]
fn a_stop_of_the_launcher_ends_before_launchd_kills_it() {
    let dir = Dir::new();
    let manager = Manager::launchd(&dir, 501);
    let stopped = |step: &Step| match step.args.first() {
        Some(first) if first == "print" => Err("Could not find service".to_owned()),
        _ => Ok(()),
    };
    manager.install(&plan(&dir, "home"), stopped).unwrap();
    let agent = read(&manager.file);
    let (_, limit) = agent.split_once("<key>ExitTimeOut</key>").unwrap();
    let limit = limit.trim().strip_prefix("<integer>").unwrap();
    let limit: u64 = limit.split_once('<').unwrap().0.parse().unwrap();
    let stops = meta_harness_launcher::Limits::default().stop;
    assert!(stops + Duration::from_secs(5) <= Duration::from_secs(limit));
}

#[test]
fn the_registered_task_must_match_the_recorded_action_and_installation() {
    let dir = Dir::new();
    let plan = plan(&dir, "data & log");
    let manager = Manager::task_scheduler(&dir, || Ok(None));
    let args = format!(
        "--headless \"{}\" launch --home \"{}\" --log \"{}\"",
        plan.program.display(),
        plan.home.display(),
        plan.log().display()
    );
    let live = || manager.checked_task(Some(&args));
    assert!(live().is_err());
    manager.install(&plan, |_| Ok(())).unwrap();
    assert_eq!(live().unwrap(), Some(plan.program.clone()));
    assert!(
        manager
            .checked_task(Some(&args.replace("data", "other")))
            .is_err()
    );
    assert!(manager.checked_task(None).is_err());
    let other = Plan::new(dir.join("elsewhere/meta"), plan.home, |_| None).unwrap();
    let saved = std::fs::read(&manager.file).unwrap();
    let manager = Manager::task_scheduler(&dir, move || Ok(Some(active(args.clone()))));
    assert!(
        manager
            .install(&other, |_| panic!("the task stays"))
            .is_err()
    );
    assert_eq!(std::fs::read(&manager.file).unwrap(), saved);
}

#[test]
fn an_interrupted_task_replacement_is_carried_on_from_either_definition() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    for (registered, removes) in [(false, false), (false, true), (true, false), (true, true)] {
        let dir = Dir::new();
        let (old, new) = (plan(&dir, "old"), plan(&dir, "new"));
        let (manager, register) = Manager::simulated_task(&dir, Some(&old));
        let act = |step: &Step| {
            match step.args[0].as_str() {
                "/Create" => {
                    let xml = std::fs::read(&step.args[4]).unwrap();
                    let made = [&old, &new]
                        .into_iter()
                        .find(|plan| manager.encode(&task_of(plan)) == xml);
                    register(Some(made.unwrap()));
                }
                "/Delete" => register(None),
                _ => {}
            }
            Ok(())
        };
        let cut = catch_unwind(AssertUnwindSafe(|| {
            manager.install(&new, |step| {
                let last = if registered { "/Run" } else { "/Create" };
                assert_ne!(step.args[0], last, "the power is off");
                act(step)
            })
        }));
        assert!(cut.is_err());
        let home = if registered { &new.home } else { &old.home };
        assert_eq!(
            manager.recorded_home(&new.program).unwrap().as_ref(),
            Some(home)
        );
        assert_eq!(
            manager.launcher(|| Ok(new.program.clone())).unwrap(),
            Some(new.program.clone())
        );
        if removes {
            manager.uninstall(|| Ok(new.program.clone()), act).unwrap();
            assert_eq!(manager.launcher(|| Ok(new.program.clone())).unwrap(), None);
        } else {
            manager.install(&new, act).unwrap();
            assert_eq!(manager.recorded_home(&new.program).unwrap(), Some(new.home));
        }
        let left = std::fs::read_dir(manager.file.parent().unwrap()).unwrap();
        assert!(manager.file.with_extension("lock").is_file());
        assert_eq!(left.count(), 1 + usize::from(!removes));
    }
}

#[test]
fn only_an_explicit_successful_absence_allows_a_fresh_task() {
    assert_eq!(task_reply(true, "null"), Ok(None));
    assert!(task_reply(false, "null").is_err());
    for reply in ["", "\u{fffd}", "unexpected", "false"] {
        assert!(task_reply(true, reply).is_err());
    }
    let args = task_arguments(&plan(&Dir::new(), "data"));
    let reply = serde_json::json!({"arguments":args,"active":true});
    assert_eq!(task_reply(true, &reply.to_string()), Ok(Some(active(args))));
}

#[test]
fn only_the_registered_task_of_this_installation_is_removed() {
    for (change, expected) in [
        ("foreign", &[][..]),
        ("missing file", &[]),
        ("query failed", &[]),
        ("delete refused", &["/End", "/Delete"]),
        ("unchanged", &["/End", "/Delete"]),
    ] {
        let dir = Dir::new();
        let plan = plan(&dir, "data");
        let args = task_arguments(&plan);
        let original = Manager::existing_task(&dir, &plan);
        let saved = std::fs::read(&original.file).unwrap();
        if change == "missing file" {
            std::fs::remove_file(&original.file).unwrap();
        }
        let manager = Manager::task_scheduler(&dir, move || match change {
            "query failed" => Err("unavailable".to_owned()),
            "foreign" => Ok(Some(active(args.replace("data", "elsewhere")))),
            _ => Ok(Some(active(args.clone()))),
        });
        let mut ran = Vec::new();
        let result = manager.uninstall(
            || Ok(plan.program.clone()),
            |step| {
                ran.push(step.args[0].clone());
                if change == "delete refused" && step.args[0] == "/Delete" {
                    return Err("denied".to_owned());
                }
                Ok(())
            },
        );
        assert_eq!(ran, expected, "{change}");
        assert_eq!(result.is_ok(), change == "unchanged", "{change}");
        match change {
            "missing file" | "unchanged" => assert!(!manager.file.exists()),
            _ => assert_eq!(std::fs::read(&manager.file).unwrap(), saved),
        }
    }
}

#[test]
fn an_absent_task_leaves_only_its_own_saved_file_to_remove() {
    let dir = Dir::new();
    let plan = plan(&dir, "data & log");
    Manager::existing_task(&dir, &plan);
    let absent = Manager::task_scheduler(&dir, || Ok(None));
    let no_task = |_: &Step| panic!("there is no registered task");
    assert!(
        absent
            .uninstall(|| Ok(dir.join("foreign")), no_task)
            .is_err()
    );
    assert!(absent.file.exists());
    absent
        .uninstall(|| Ok(plan.program.clone()), no_task)
        .unwrap();
    assert!(!absent.file.exists());
    absent
        .uninstall(|| panic!("nothing left"), no_task)
        .unwrap();
}

#[test]
fn an_unconfirmed_task_deletion_keeps_the_ownership_record() {
    for confirmed in [false, true] {
        let dir = Dir::new();
        let plan = plan(&dir, "data");
        let args = task_arguments(&plan);
        let original = Manager::existing_task(&dir, &plan);
        let saved = std::fs::read(&original.file).unwrap();
        let attempted = dir.join("attempted");
        let manager = Manager::task_scheduler(&dir, move || {
            if !attempted.exists() {
                return Ok(Some(active(args.clone())));
            }
            if confirmed {
                Ok(None)
            } else {
                Err("scheduler unavailable".to_owned())
            }
        });
        let result = manager.uninstall(
            || Ok(plan.program.clone()),
            |step| {
                if step.args[0] == "/Delete" {
                    put(dir.join("attempted"), "");
                    return Err("delete reply lost".to_owned());
                }
                Ok(())
            },
        );
        if confirmed {
            assert_eq!(result.unwrap(), ["delete reply lost"]);
            assert!(!manager.file.exists());
        } else {
            let failure = result.unwrap_err();
            assert!(
                failure.contains("scheduler unavailable") && failure.contains("delete reply lost")
            );
            assert_eq!(std::fs::read(&manager.file).unwrap(), saved);
        }
    }
}

#[test]
fn a_failed_install_never_registers_a_retired_task_from_saved_xml() {
    let dir = Dir::new();
    Manager::existing_task(&dir, &plan(&dir, "retired"));
    let (manager, register) = Manager::simulated_task(&dir, None);
    let saved = std::fs::read(&manager.file).unwrap();
    let mut actions = Vec::new();
    let new = plan(&dir, "new");
    let failed = manager.install(&new, |step| {
        actions.push(step.args[0].clone());
        match step.args[0].as_str() {
            "/Create" => register(Some(&new)),
            "/Delete" => register(None),
            "/Run" => return Err("start failed".into()),
            _ => {}
        }
        Ok(())
    });
    assert!(failed.is_err());
    assert_eq!(actions, ["/Create", "/Run", "/End", "/Delete"]);
    assert_eq!(std::fs::read(&manager.file).unwrap(), saved);
}

#[test]
fn a_damaged_login_file_stays_in_place_with_steps_to_recover() {
    let dir = Dir::new();
    for (manager, inspect, stop) in [
        (
            Manager::launchd(&dir, 501),
            "launchctl print",
            "launchctl bootout",
        ),
        (
            Manager::systemd(&dir),
            "systemctl --user show",
            "systemctl --user stop",
        ),
    ] {
        let launcher = dir.join("Pat's install/bin/meta");
        put(&manager.file, "<");
        for error in [
            manager.recorded_home(&launcher).unwrap_err(),
            manager
                .uninstall(|| Ok(launcher.clone()), |_| unreachable!())
                .unwrap_err(),
        ] {
            let command = format!(
                r"'{}' service install",
                launcher.display().to_string().replace('\'', r"'\''")
            );
            for step in [inspect, stop, "META_HARNESS_HOME", &command] {
                assert!(error.contains(step), "{error}");
            }
        }
        assert_eq!(read(&manager.file), "<");
    }
}

#[test]
fn rollback_leaves_a_replacement_task_alone() {
    for changed_after in ["/Run", "/End", "/Delete", "/Create"] {
        let dir = Dir::new();
        let old = plan(&dir, "old");
        let new = plan(&dir, "new");
        let other = plan(&dir.join("other"), "data");
        let (manager, register) = Manager::simulated_task(&dir, Some(&old));
        let mut rollback = false;
        let mut changed = false;
        let failure = manager
            .install(&new, |step| {
                assert!(!changed, "{step:?}");
                let command = step.args[0].as_str();
                match command {
                    "/Create" => register(Some(if rollback { &old } else { &new })),
                    "/Delete" => register(None),
                    "/Run" => rollback = true,
                    _ => {}
                }
                if rollback && command == changed_after {
                    changed = true;
                    register(Some(&other));
                    put(&manager.file, manager.encode(&task_of(&other)));
                }
                if command == "/Run" {
                    Err("start failed".into())
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
        assert!(failure.contains("task"), "{failure}");
        assert!(manager.locked_task_at(&other.program).unwrap().1.is_some());
    }
}

#[test]
fn two_prefixes_cannot_replace_the_same_pending_task() {
    let dir = Dir::new();
    let manager = Manager::task_scheduler(&dir, || Ok(None));
    let other = Manager::task_scheduler(&dir, || Ok(None));
    let first = plan(&dir, "first");
    manager
        .install(&first, |step| {
            if step.args[0] == "/Create" {
                let second = plan(&dir.join("other"), "second");
                assert!(other.install(&second, |_| Ok(())).is_err());
                assert!(
                    other
                        .uninstall(|| Ok(second.program.clone()), |_| Ok(()))
                        .is_err()
                );
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(
        manager.recorded_home(&first.program).unwrap(),
        Some(first.home)
    );
}
