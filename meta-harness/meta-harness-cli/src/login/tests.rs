use super::*;
use std::time::Duration;

use crate::testing::{Dir, put, read};

fn plan(dir: &Path, home: &str) -> Plan {
    Plan::new(dir.join("A & B/$bin/meta"), dir.join(home), |name| {
        (name == "PATH").then(|| "/usr/bin:/Users/p/.local/bin".to_owned())
    })
    .unwrap()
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
fn every_service_file_names_its_data_folder_and_one_that_does_not_is_refused() {
    let dir = Dir::new();
    for (manager, odd) in [
        (Manager::launchd(&dir, 501), "data $ \"q\" 100% & <x>"),
        (
            Manager::systemd(&dir.join("config")),
            "data $ \"q\" 100% & <x>",
        ),
        (Manager::task_scheduler(&dir), "data 100% & <x>\\"),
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
            manager.recorded_home(),
            Ok(Some(plan.home)),
            "{:?}",
            manager.file
        );
    }
    let systemd = Manager::systemd(&dir.join("config"));
    put(&systemd.file, "[Service]\nExecStart=/bin/meta serve\n");
    assert!(systemd.recorded_home().is_err());
}

#[test]
fn each_login_service_starts_the_installed_program_with_its_data_folder() {
    let dir = Dir::new();
    let plan = plan(&dir, "data");
    let program = dir.join("A & B/$bin/meta").display().to_string();
    let unit = format!("\nExecStart=\"{}\" launch\n", program.replace('\\', "\\\\"));
    assert!(unit_of(&plan).contains(&unit), "{}", unit_of(&plan));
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

    let task = Manager::task_scheduler(&dir);
    let xml = task.file.display().to_string();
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
#[test]
fn a_launch_agent_is_bootstrapped_only_once_launchd_has_released_the_old_job() {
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
    assert!(ran.last().unwrap().contains("bootstrap"));
    let fresh = Manager::launchd(&dir.join("fresh"), 501);
    let (stuck, ran) = attempt(&fresh, &plan(&dir, "data"), |_| Ok(()));
    assert!(stuck.unwrap_err().contains("has not stopped"));
    assert!(ran.iter().all(|command| !command.contains("bootstrap")));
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
    assert_eq!(manager.recorded_home(), Ok(Some(old.home)));
}

#[test]
fn uninstall_keeps_the_service_file_unless_the_service_stopped_or_was_not_loaded() {
    let dir = Dir::new();
    let task = Manager::task_scheduler(&dir);
    let plan = plan(&dir, "data");
    task.install(&plan, |_| Ok(())).unwrap();
    let mut ran = Vec::new();
    let refused = task.uninstall(|step| {
        ran.push(step.args[0].clone());
        Err("Operation not permitted".to_owned())
    });
    assert!(refused.is_err());
    assert_eq!(ran, ["/End"]);
    assert!(task.file.exists());
    let not_running = "ERROR: The task is not currently running.";
    assert_eq!(
        task.uninstall(|_| Err(not_running.to_owned()))
            .unwrap()
            .len(),
        2
    );
    assert!(!task.file.exists());
    put(plan.home.join("meta-harness.sqlite"), "");
    assert!(task.uninstall(|_| Ok(())).is_ok());
    assert!(plan.home.join("meta-harness.sqlite").exists());
    let mut ran = Vec::new();
    Manager::systemd(&dir.join("config"))
        .uninstall(|step| {
            ran.push((step.program, step.args.join(" ")));
            Ok(())
        })
        .unwrap();
    assert_eq!(
        ran,
        [("systemctl", "--user stop meta-harness.service".to_owned())]
    );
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
    let mac = Manager::for_platform("macos", home(), Some(501), |_| None).unwrap();
    assert!(mac.file.starts_with("/home/p/Library/LaunchAgents"));
    let folder = std::env::temp_dir().join("Local");
    let local = |name: &str| (name == "LOCALAPPDATA").then(|| folder.clone().into());
    let windows = Manager::for_platform("windows", home(), None, local).unwrap();
    assert!(windows.file.starts_with(folder.join("Meta-Harness")));
    assert!(Manager::for_platform("windows", home(), None, |_| None).is_err());
    assert!(Manager::for_platform("freebsd", home(), Some(1), |_| None).is_err());
    assert!(Manager::for_platform("linux", None, None, |_| None).is_err());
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
