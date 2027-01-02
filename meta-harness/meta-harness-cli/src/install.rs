use std::path::{Path, PathBuf};
use std::time::Duration;

use meta_harness_core::{
    Answer, Unanswered, asked, check_databases, default_home, settle, t3_version,
};
use meta_harness_launcher::{
    Installation, bundle_info, check_home, is_program, open_home, real_place, release_home,
    this_program,
};

use crate::USAGE;
use crate::login;

const TASK_UNCHANGED: u8 = 4;
const NOTICES: [&str; 3] = ["LICENSE", "LICENSE-t3code", "THIRD_PARTY_NOTICES.md"];
const SERVICE_STOPS: Duration = Duration::from_secs(30);
const STEP: Duration = Duration::from_secs(300);
const RUNS_BY_HAND: &str = "Meta-Harness still runs, but not as the login service, so its files \
    stay. End `meta serve` with Ctrl-C where it runs, then uninstall again.";
const PROGRAMS: [&str; 3] = ["liq", "meta", "meta-launcher"];

#[cfg(test)]
fn install_files(
    bundle: &Path,
    prefix: &Path,
    platform: &str,
    homes: &[PathBuf],
) -> Result<PathBuf, String> {
    prepare(bundle, prefix, platform, || Ok(homes.to_vec()))?.install()
}

fn prepare<'a>(
    bundle: &'a Path,
    prefix: &Path,
    platform: &str,
    homes: impl FnOnce() -> Result<Vec<PathBuf>, String>,
) -> Result<meta_harness_launcher::Prepared<'a>, String> {
    let (_, target) = bundle_info(bundle)?;
    if target != platform {
        return Err(format!("download is for {target}, not {platform}"));
    }
    let programs = PROGRAMS.map(|name| format!("bin/{name}{}", std::env::consts::EXE_SUFFIX));
    let needed = programs.iter().map(String::as_str).chain(NOTICES);
    for needed in needed
        .map(|name| bundle.join(name))
        .chain([t3_in(bundle, platform)])
    {
        if !needed.is_file() {
            return Err(format!("download lacks {}", needed.display()));
        }
    }
    let t3 = t3_in(bundle, platform);
    if !is_program(&t3) {
        return Err(format!("{} cannot be run", t3.display()));
    }
    Installation::at(prefix).prepare_install(bundle, || check_homes(prefix, &homes()?))
}

fn check_homes(prefix: &Path, homes: &[PathBuf]) -> Result<(), String> {
    if let Some(data) = data_in_installation(prefix, homes) {
        return Err(format!(
            "The data folder {} lies in the installation that an upgrade replaces, so nothing was \
             changed. Run `meta service uninstall`, move the folder outside {}, set \
             META_HARNESS_HOME to its new place and install again.",
            data.display(),
            prefix.display()
        ));
    }
    for home in homes {
        check_home(home)?;
        check_databases(home)?;
    }
    Ok(())
}

pub(crate) fn may_serve(home: &Path) -> Result<(), String> {
    let program = this_program()?;
    if let Ok(installation) = Installation::of_version(&program) {
        installation.may_serve(&program)?;
    }
    open_home(home)
}

pub(crate) fn check_served(
    manager: &login::Manager,
    installation: &Installation,
    home: &Path,
) -> Result<(), String> {
    let launcher = manager.launcher(|| Ok(installation.launcher()))?;
    let ours = launcher.is_some_and(|program| login::starts(&program, &installation.launcher()));
    match manager
        .recorded_home(&installation.launcher())?
        .filter(|_| ours)
    {
        Some(served) if real_place(&served) != real_place(home) => Err(format!(
            "Nothing was changed: the login service of this installation uses the data in {}, but \
             this is about {}. A change of version reaches both, but backs up only one. Set \
             META_HARNESS_HOME to the first.",
            served.display(),
            home.display()
        )),
        _ => Ok(()),
    }
}

pub(crate) fn lasting_liq(program: &Path) -> PathBuf {
    Installation::of_version(program).map_or_else(
        |_| program.with_file_name(format!("liq{}", std::env::consts::EXE_SUFFIX)),
        |installation| installation.beside_launcher("liq"),
    )
}

fn installation() -> Result<Installation, String> {
    Installation::of_version(&this_program()?)
}

pub(crate) fn version() -> Result<String, String> {
    let program = this_program()?;
    let installed = program.ancestors().nth(2).map(bundle_info);
    Ok(match installed {
        Some(Ok((version, _))) => version,
        _ => env!("CARGO_PKG_VERSION").to_owned(),
    })
}

pub(crate) fn this_platform() -> Result<&'static str, String> {
    t3_platform(std::env::consts::OS, std::env::consts::ARCH)
}

fn t3_platform(os: &str, arch: &str) -> Result<&'static str, String> {
    match (os, arch) {
        ("macos", "aarch64") => Ok("darwin-arm64"),
        ("linux", "x86_64") => Ok("linux-x64"),
        ("windows", "x86_64") => Ok("win32-x64"),
        (os, arch) => Err(format!("Meta-Harness has no T3 Code for {os} {arch}.")),
    }
}

fn t3_in(version: &Path, platform: &str) -> PathBuf {
    version
        .join("lib/meta-harness")
        .join(format!("t3-{}-{platform}", t3_version()))
        .join(format!("t3{}", std::env::consts::EXE_SUFFIX))
}

pub(crate) fn installed_t3() -> Result<PathBuf, String> {
    let platform = this_platform()?;
    let program = this_program()?;
    let version = program
        .ancestors()
        .nth(2)
        .ok_or("This program has no folder.")?;
    Ok(t3_in(version, platform))
}

fn download_options(
    args: &[&str],
    usual: Result<PathBuf, String>,
) -> Result<(PathBuf, bool), String> {
    let (mut prefix, mut service) = (None, true);
    let mut rest = args;
    while let Some((flag, more)) = rest.split_first() {
        rest = match (*flag, more) {
            ("--prefix", [path, after @ ..]) if prefix.is_none() => {
                prefix = Some(PathBuf::from(path));
                after
            }
            ("--no-service", after) => {
                service = false;
                after
            }
            _ => return Err(format!("meta install does not take {flag}\n{USAGE}")),
        };
    }
    let prefix = prefix.map_or(usual, Ok)?;
    if !prefix.is_absolute() {
        return Err("--prefix must be absolute.".to_owned());
    }
    Ok((prefix, service))
}

fn usual_prefix() -> Result<PathBuf, String> {
    if cfg!(windows) {
        let local = std::env::var_os("LOCALAPPDATA");
        let local = local.ok_or("LOCALAPPDATA is not set, so Meta-Harness has no place.")?;
        return Ok(PathBuf::from(local).join("Programs").join("Meta-Harness"));
    }
    let home = std::env::home_dir().ok_or("The home folder is unknown; pass --prefix.")?;
    Ok(home.join(".local").join("meta-harness"))
}

pub(crate) fn install_download(args: &[&str]) -> Result<(), String> {
    let (prefix, service) = download_options(args, usual_prefix())?;
    let platform = this_platform()?;
    let bundle = std::env::current_exe()
        .map_err(|e| format!("Could not find this program: {e}"))?
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or("meta install runs from the bin folder of an unpacked download.")?;
    let manager = login::Manager::current()?;
    install_with(
        &bundle,
        &prefix,
        platform,
        service,
        || {
            installation_homes(
                default_home()?,
                &manager,
                &Installation::at(&prefix).launcher(),
            )
        },
        |launcher| manager.locked_task_at(launcher),
        |program, args, quiet| {
            let mut command = std::process::Command::new(program);
            command.args(args);
            if quiet {
                let what = format!("{} {}", program.display(), args.join(" "));
                let answer = ask(command, &what, STEP);
                answer
                    .map(|answer| answer.success)
                    .map_err(|why| std::io::Error::other(String::from(why)))
            } else {
                let mut child = command.spawn()?;
                match child.wait() {
                    Ok(status) if status.code() == Some(i32::from(TASK_UNCHANGED)) => {
                        Err(std::io::Error::other(
                            "service installation refused before changing the task",
                        ))
                    }
                    Ok(status) => Ok(status.success()),
                    Err(error) => {
                        eprintln!("meta: Could not wait for the service installer: {error}");
                        Ok(false)
                    }
                }
            }
        },
    )
}

fn installation_homes(
    home: PathBuf,
    manager: &login::Manager,
    launcher: &Path,
) -> Result<Vec<PathBuf>, String> {
    Ok(std::iter::once(home)
        .chain(manager.recorded_home(launcher)?)
        .collect())
}

fn restart_task(
    run: &mut impl FnMut(&Path, &[&str], bool) -> std::io::Result<bool>,
) -> Result<(), String> {
    match run(
        Path::new("schtasks"),
        &["/Run", "/TN", "Meta-Harness"],
        true,
    ) {
        Ok(true) => Ok(()),
        Ok(false) => Err("schtasks /Run failed".to_owned()),
        Err(error) => Err(error.to_string()),
    }
}

fn install_with(
    bundle: &Path,
    prefix: &Path,
    platform: &str,
    service: bool,
    homes: impl Fn() -> Result<Vec<PathBuf>, String>,
    task: impl Fn(&Path) -> Result<login::TaskSnapshot, String>,
    mut run: impl FnMut(&Path, &[&str], bool) -> std::io::Result<bool>,
) -> Result<(), String> {
    let mut prepared = prepare(bundle, prefix, platform, &homes)?;
    let installation = Installation::at(prefix);
    let before = installation.state()?;
    let query = || task(&installation.launcher());
    let (task_lock, previous) = if platform == "win32-x64" {
        query()?
    } else {
        (None, None)
    };
    if previous.is_some() {
        prepared.check_task_programs()?;
    }
    let restart = |old: &login::Task, run: &mut _| {
        let (_lock, current) = query()?;
        let current = current.ok_or("The previous login task is missing.")?;
        if old.arguments != current.arguments {
            return Err("The previous login task changed.".to_owned());
        }
        if current.active {
            Ok(())
        } else {
            restart_task(run)
        }
    };
    let check_previous = || {
        if installation.state()? != before {
            return Err("The previous installation changed.".to_owned());
        }
        installation.check_task_programs()?;
        check_homes(prefix, &homes()?)
    };
    let schtasks = Path::new("schtasks");
    let ended = previous.as_ref().filter(|task| {
        task.active && run(schtasks, &["/End", "/TN", "Meta-Harness"], true).unwrap_or(false)
    });
    drop(task_lock);
    let replaced = before.as_ref().map(|state| state.current.as_str());
    let staged = replaced.filter(|current| service && !current.is_empty());
    let installed = if staged.is_some() {
        prepared.stage().map(|(path, lock)| (path, Some(lock)))
    } else {
        prepared.install().map(|path| (path, None))
    };
    if let Some(old) = ended
        && (installed.is_err() || !service)
    {
        let checked = if installed.is_err() {
            check_previous()
        } else {
            Ok(())
        };
        if let Err(error) = checked.and_then(|()| restart(old, &mut run)) {
            let failure = format!("Could not restart the previous task: {error}");
            return Err(match installed {
                Err(reason) => format!("{reason}. {failure}"),
                Ok(_) => failure,
            });
        }
    }
    let (program, lock) = installed?;
    if service {
        let mut args = vec!["service", "install"];
        args.extend(staged.iter().flat_map(|from| ["--from", from]));
        drop(prepared);
        let started = run(&program, &args, false);
        drop(lock);
        if !matches!(started, Ok(true)) {
            let held = installation.hold();
            if staged.is_some()
                && let (Some(version), Ok(lock)) = (program.ancestors().nth(2), &held)
            {
                lock.discard(version);
            }
            let recovery = ended.map(|old| {
                held.and_then(|_lock| {
                    check_previous()?;
                    restart(old, &mut run)
                })
            });
            let reason = match started {
                Err(error) => format!("Could not run {}: {error}", program.display()),
                _ if staged.is_some() && installation.state()? == before => format!(
                    "Meta-Harness {} did not start as the login service, so the installed version \
                     stays in {}. Try installing again; --no-service installs without starting it",
                    bundle_info(bundle)?.0,
                    prefix.display()
                ),
                _ => format!(
                    "the files are installed in {}, but the login service did not start; \
                     --no-service installs without it",
                    prefix.display()
                ),
            };
            return Err(match recovery {
                Some(Err(failure)) => {
                    format!("{reason}. Could not restart the previous task: {failure}")
                }
                _ => reason,
            });
        }
    }
    println!(
        "Installed Meta-Harness {} in {}",
        bundle_info(bundle)?.0,
        prefix.display()
    );
    let bin = prefix.join("bin");
    let path = std::env::var_os("PATH").unwrap_or_default();
    if !std::env::split_paths(&path).any(|folder| folder == bin) {
        println!(
            "Add {} to your PATH to run meta from any folder.",
            bin.display()
        );
    }
    Ok(())
}

pub(crate) fn install_service(
    home: PathBuf,
    from: Option<&str>,
) -> Result<(), crate::sessions::Refused> {
    let mut code = TASK_UNCHANGED;
    install_service_at(
        &this_program()?,
        from,
        home.clone(),
        &login::Manager::current()?,
        |step| {
            code = 1;
            run_step(step)
        },
    )
    .map_err(|text| crate::sessions::Refused { text, code })?;
    login::check_systemd_service(&home);
    println!("Installed the Meta-Harness login service.");
    if cfg!(target_os = "linux") && !lingering() {
        eprintln!(
            "meta: Meta-Harness stops when you log out. To keep it running, an administrator \
             runs once: sudo loginctl enable-linger \"$(id -un)\""
        );
    }
    Ok(())
}

fn install_service_at(
    program: &Path,
    from: Option<&str>,
    home: PathBuf,
    manager: &login::Manager,
    run: impl FnMut(&login::Step) -> Result<(), String>,
) -> Result<(), String> {
    let installation = Installation::of_version(program)?;
    let held = installation.hold()?;
    let staged = match from {
        Some(expected) => Some(held.staged_install(program, expected)?),
        None => {
            installation.may_serve(program)?;
            None
        }
    };
    check_homes(
        installation.prefix(),
        &installation_homes(home.clone(), manager, &installation.launcher())?,
    )?;
    let plan = login::Plan::new(installation.launcher(), home, |name| {
        std::env::var(name).ok()
    })?;
    manager.install_with(
        &plan,
        || staged.as_ref().map_or(Ok(()), |staged| staged.activate()),
        || staged.as_ref().map_or(Ok(()), |staged| staged.take_back()),
        run,
    )?;
    if let Some(staged) = staged {
        staged.keep();
    }
    Ok(())
}

fn lingering() -> bool {
    let user = std::env::var("USER").unwrap_or_default();
    let mut command = std::process::Command::new("loginctl");
    command.args(["show-user", &user, "--property=Linger"]);
    ask(command, "loginctl", Duration::from_secs(10))
        .is_ok_and(|answer| answer.stdout.trim() == "Linger=yes")
}

pub(crate) fn ask(
    command: std::process::Command,
    what: &str,
    limit: Duration,
) -> Result<Answer, Unanswered> {
    let asked = asked(command, what, "", limit, 1024 * 1024);
    tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(asked))
}

pub(crate) fn remove_login_service() -> Result<(), String> {
    remove_service(
        &login::Manager::current()?,
        || Ok(installation()?.launcher()),
        run_step,
    )
}

fn remove_service(
    manager: &login::Manager,
    launcher: impl Fn() -> Result<PathBuf, String>,
    run: impl FnMut(&login::Step) -> Result<(), String>,
) -> Result<(), String> {
    for failure in manager.uninstall(launcher, run)? {
        eprintln!("meta: warning: {failure}");
    }
    println!("Removed the Meta-Harness login service.");
    Ok(())
}

fn removes_data(prefix: &Path, home: &Path) -> bool {
    let home = real_place(home);
    home == real_place(prefix) || home.starts_with(real_place(&prefix.join("versions")))
}

fn data_in_installation(prefix: &Path, homes: &[PathBuf]) -> Option<PathBuf> {
    homes
        .iter()
        .find(|home| removes_data(prefix, home))
        .cloned()
}

pub(crate) async fn uninstall() -> Result<(), String> {
    let manager = login::Manager::current()?;
    uninstall_at(
        installation()?.prefix(),
        &default_home()?,
        &manager,
        run_step,
    )
    .await
}

async fn uninstall_at(
    prefix: &Path,
    home: &Path,
    manager: &login::Manager,
    run: impl FnMut(&login::Step) -> Result<(), String>,
) -> Result<(), String> {
    let installation = Installation::at(prefix);
    let served = manager.recorded_home(&installation.launcher())?;
    let homes: Vec<PathBuf> = std::iter::once(home.to_path_buf())
        .chain(served.clone())
        .collect();
    if let Some(data) = data_in_installation(prefix, &homes) {
        return Err(format!(
            "The data folder {} lies in the installation that uninstall removes, so nothing was \
             removed. Run `meta service uninstall`, move the folder outside {}, set \
             META_HARNESS_HOME to its new place and then uninstall again.",
            data.display(),
            prefix.display()
        ));
    }
    let held = installation.hold()?;
    held.check_removal()?;
    let other = manager
        .launcher(|| Ok(installation.launcher()))?
        .filter(|program| !login::starts(program, &installation.launcher()));
    let served = served.filter(|_| other.is_none());
    if served.is_none() && held.runs(Duration::ZERO)? {
        return Err(RUNS_BY_HAND.to_owned());
    }
    if let Some(other) = other {
        println!(
            "The login service stays, because it belongs to another installation, {}.",
            other.display()
        );
    } else {
        remove_service(manager, || Ok(installation.launcher()), run)?;
    }
    if held.runs(SERVICE_STOPS)? {
        return Err(RUNS_BY_HAND.to_owned());
    }
    if let Some(served) = served.filter(|served| served.is_dir()) {
        settle(&served).await.map_err(|error| {
            format!("{error} The login service is removed, but its files stay. Uninstall again.")
        })?;
    }
    for home in &homes {
        release_home(home);
    }
    for stays in held.remove()? {
        println!(
            "{} stays, because Meta-Harness did not install it.",
            stays.display()
        );
    }
    println!(
        "Meta-Harness is uninstalled; its data stays in {}.",
        home.display()
    );
    Ok(())
}

fn run_step(step: &login::Step) -> Result<(), String> {
    run_within(step, STEP)
}

pub(crate) fn run_within(step: &login::Step, limit: Duration) -> Result<(), String> {
    let mut command = std::process::Command::new(step.program);
    if step.program == "systemctl" {
        command.env("LC_ALL", "C");
    }
    command.args(&step.args);
    let what = format!("{} {} failed", step.program, step.args.join(" "));
    Ok(ask(command, &what, limit)?.said().map(drop)?)
}

#[cfg(test)]
mod tests {
    mod staging;

    use super::*;
    use crate::testing::{Dir, put, put_program, read};

    fn task(active: bool) -> login::Task {
        login::Task {
            arguments: "meta launch".into(),
            active,
        }
    }

    fn running_task() -> impl Fn(&Path) -> Result<login::TaskSnapshot, String> {
        let active = std::cell::Cell::new(true);
        move |_| Ok((None, Some(task(active.replace(false)))))
    }

    fn program(folder: &Path, name: &str) -> PathBuf {
        let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        folder.join("bin").join(name)
    }

    fn download(root: &Path, version: &str, platform: &str) -> PathBuf {
        let bundle = root.join(format!("download-{version}"));
        for name in PROGRAMS {
            put_program(program(&bundle, name), format!("{name} {version}"));
        }
        put_program(t3_in(&bundle, platform), format!("t3 for {version}"));
        for notice in NOTICES {
            put(bundle.join(notice), notice);
        }
        put(
            bundle.join("bundle-info"),
            format!("{version}\n{platform}\n"),
        );
        bundle
    }

    #[tokio::test]
    async fn a_download_is_installed_behind_the_launcher_and_after_an_update_has_ended() {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let installation = Installation::at(&prefix);
        let install = |version: &str| {
            let bundle = download(&root, version, "test-x64");
            install_files(&bundle, &prefix, "test-x64", &[])
        };
        let launcher = install("1.0.0").unwrap();
        assert_eq!(launcher, program(&prefix, "meta"));
        assert_eq!(read(launcher), "meta-launcher 1.0.0");
        assert_eq!(read(program(&prefix, "liq")), "meta-launcher 1.0.0");
        let current = installation.state().unwrap().unwrap().current;
        for name in ["meta", "liq"] {
            let installed = installation.program(&current, name).unwrap();
            assert_eq!(read(installed), format!("{name} 1.0.0"));
        }
        let serving = installation.program(&current, "meta").unwrap();
        assert_eq!(lasting_liq(&serving), program(&prefix, "liq"));
        let built = lasting_liq(&root.join("debug").join("meta"));
        assert_eq!(built.parent(), Some(&*root.join("debug")));
        let held = installation.hold().unwrap();
        assert!(install("1.1.0").unwrap_err().contains("Another"));
        let home = root.join("unknown");
        put(home.join("meta-harness.sqlite"), "unknown");
        let bundle = download(&root, "1.1.0", "test-x64");
        let refused = install_files(&bundle, &prefix, "test-x64", &[home]);
        assert!(refused.unwrap_err().contains("Another"));
        drop(held);
        let interrupted = r#"{"current":"1.0.0_1","update":{"to":"1.1.0_1","home":"/","databases":[],"phase":"begun"}}"#;
        put(prefix.join("versions/state.json"), interrupted);
        assert!(install("1.2.0").unwrap_err().contains("interrupted"));
        assert_eq!(read(program(&prefix, "meta")), "meta-launcher 1.0.0");
        assert!(!prefix.join("versions/1.2.0_1").exists());
        let manager = login::Manager::systemd(&root.join("config"));
        let refused = uninstall_at(&prefix, &root.join("data"), &manager, |_| {
            panic!("the service stays")
        })
        .await;
        assert!(refused.unwrap_err().contains("interrupted"));
    }

    #[tokio::test]
    async fn a_new_or_forgotten_installation_cannot_adopt_unverified_t3_data() {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let bundle = download(&root, "1.0.0", "test-x64");
        let home = root.join("data");
        let homes = [root.join("empty"), home.clone()];
        let install = |prefix: &Path| install_files(&bundle, prefix, "test-x64", &homes);
        let launcher = install(&prefix).unwrap();
        let manager = login::Manager::systemd(&root.join("config"));
        let database = home.join("t3/userdata/statev2.sqlite");
        put(&database, "unknown");
        let refused = |prefix: &Path| {
            assert!(install(prefix).unwrap_err().contains("T3"));
            assert_eq!(read(&database), "unknown");
        };
        refused(&root.join("new"));
        assert!(!root.join("new").exists());
        uninstall_at(&prefix, &home, &manager, |_| Ok(()))
            .await
            .unwrap();
        refused(&prefix);
        assert!(!launcher.exists());
        install_files(&bundle, &prefix, "test-x64", &[]).unwrap();
        let state = prefix.join("versions/state.json");
        std::fs::remove_file(&state).unwrap();
        refused(&prefix);
        assert!(!state.exists());
        assert_eq!(read(launcher), "meta-launcher 1.0.0");
    }

    #[test]
    fn install_distinguishes_absent_databases_from_incomplete_or_unrecognized_data() {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let bundle = download(&root, "1.0.0", "test-x64");
        for file in [
            "meta-harness.sqlite",
            "meta-harness.sqlite-journal",
            "t3/userdata/server-owner.sqlite",
            "t3/userdata/statev2.sqlite-wal",
            "t3/userdata/statev2.sqlite-shm",
            "t3/userdata/statev2.sqlite-journal",
            "t3/userdata/before-update/statev2.sqlite",
        ] {
            let home = root.join(file.replace('/', "-"));
            put(home.join(file), "retained");
            assert!(
                install_files(&bundle, &prefix, "test-x64", std::slice::from_ref(&home)).is_err(),
                "{file}"
            );
            assert_eq!(read(home.join(file)), "retained");
            assert!(!prefix.exists());
        }
    }

    #[test]
    fn a_download_that_cannot_be_installed_changes_nothing() {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let bundle = download(&root, "1.0.0", "test-x64");
        let data = prefix.join("versions/data");
        let refused = |platform: &str, homes: &[PathBuf]| {
            install_files(&bundle, &prefix, platform, homes).unwrap_err()
        };
        assert!(refused("other-x64", &[]).contains("not other-x64"));
        assert!(refused("test-x64", &[data]).contains("nothing was"));
        for info in ["1.0.0\n", "1.0.0\ntest-x64\nmore\n", "../1.0.0\ntest-x64\n"] {
            put(bundle.join("bundle-info"), info);
            refused("test-x64", &[]);
        }
        put(bundle.join("bundle-info"), "1.0.0\ntest-x64\n");
        for part in [
            program(&bundle, "liq"),
            program(&bundle, "meta-launcher"),
            t3_in(&bundle, "test-x64"),
            bundle.join("LICENSE"),
        ] {
            std::fs::remove_file(&part).unwrap();
            assert!(refused("test-x64", &[]).contains("lacks"));
            put_program(&part, "");
        }
        #[cfg(unix)]
        {
            put(t3_in(&bundle, "test-x64").with_extension("new"), "");
            let t3 = t3_in(&bundle, "test-x64");
            std::fs::rename(t3.with_extension("new"), &t3).unwrap();
            assert!(refused("test-x64", &[]).contains("cannot be run"));
            put_program(t3, "");
        }
        assert!(!prefix.exists());
        let refused = install_files(&bundle, &bundle.join("new"), "test-x64", &[]).unwrap_err();
        assert!(refused.contains("in the download itself"), "{refused}");
        assert!(!bundle.join("new").exists());
    }

    #[test]
    fn data_in_the_installation_is_found() {
        let root = Path::new("/opt/mh");
        for (home, refused) in [
            ("/opt/mh/versions/data", true),
            ("/opt/mh", true),
            ("/opt/mh/versions-data", false),
            ("/home/p/.meta-harness", false),
        ] {
            assert_eq!(removes_data(root, Path::new(home)), refused, "{home}");
        }
        let inside = PathBuf::from("/opt/mh/versions/data");
        let homes = [PathBuf::from("/home/p"), inside.clone()];
        assert_eq!(data_in_installation(root, &homes), Some(inside));
        let root = Dir::new();
        let prefix = root.join("prefix");
        std::fs::create_dir(&prefix).unwrap();
        assert!(removes_data(&prefix, &root.join("missing/../prefix")));
        #[cfg(unix)]
        {
            let link = root.join("link");
            std::os::unix::fs::symlink(&prefix, &link).unwrap();
            for (prefix, home) in [(&prefix, &link), (&link, &prefix)] {
                assert!(removes_data(prefix, home));
                assert!(removes_data(prefix, &home.join("versions/data")));
                assert!(!removes_data(prefix, &home.join("data")));
            }
        }
    }

    #[tokio::test]
    async fn uninstall_keeps_a_data_folder_inside_the_installation_and_otherwise_removes_all_but_data()
     {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let bundle = download(&root, "1.0.0", "test-x64");
        let program = install_files(&bundle, &prefix, "test-x64", &[]).unwrap();
        let manager = login::Manager::systemd(&root.join("config"));
        let plan = |home: PathBuf| login::Plan::new(program.clone(), home, |_| None).unwrap();
        let inside = prefix.join("versions/data");
        manager.install(&plan(inside.clone()), |_| Ok(())).unwrap();
        std::fs::create_dir_all(&inside).unwrap();
        let outside = root.join("data");
        let refused = uninstall_at(&prefix, &outside, &manager, |_| Ok(()))
            .await
            .unwrap_err();
        assert!(refused.contains("nothing was"), "{refused}");
        assert!(program.exists() && manager.file.exists());
        assert!(
            refused.contains("Run `meta service uninstall`"),
            "{refused}"
        );
        remove_service(&manager, || Ok(program.clone()), |_| Ok(())).unwrap();
        std::fs::rename(&inside, &outside).unwrap();
        let version = Installation::at(&prefix).program("1.0.0_1", "meta");
        let version = version.unwrap();
        install_service_at(&version, None, outside.clone(), &manager, |_| Ok(())).unwrap();
        put(outside.join("meta-harness.sqlite"), "data");
        let owner = outside.join("t3/userdata/server-owner.sqlite");
        put(&owner, "");
        let owner = rusqlite::Connection::open(owner).unwrap();
        owner.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let refused = uninstall_at(&prefix, &outside, &manager, |_| Ok(()))
            .await
            .unwrap_err();
        assert!(refused.contains("T3 still runs"), "{refused}");
        assert!(program.exists() && !manager.file.exists());
        drop(owner);
        manager.install(&plan(outside.clone()), |_| Ok(())).unwrap();
        uninstall_at(&prefix, &outside, &manager, |_| Ok(()))
            .await
            .unwrap();
        assert!(!prefix.exists() && !manager.file.exists());
        assert!(outside.join("meta-harness.sqlite").exists());
    }

    #[test]
    fn a_change_of_version_keeps_to_the_data_folder_of_its_login_service() {
        let root = Dir::new();
        let installation = Installation::at(root.join("prefix"));
        let manager = login::Manager::systemd(&root.join("config"));
        let check = |home: &str| check_served(&manager, &installation, &root.join(home));
        assert_eq!(check("other"), Ok(()));
        let install = |launcher: PathBuf| {
            let plan = login::Plan::new(launcher, root.join("data"), |_| None).unwrap();
            manager.install(&plan, |_| Ok(())).unwrap();
        };
        install(root.join("elsewhere/bin/meta"));
        assert_eq!(check("other"), Ok(()));
        install(installation.launcher());
        assert_eq!(check("data"), Ok(()));
        let refused = check("other").unwrap_err();
        for folder in ["data", "other"] {
            let named = root.join(folder).display().to_string();
            assert!(refused.contains(&named), "{refused}");
        }
    }

    #[tokio::test]
    async fn neither_uninstall_command_removes_another_installations_service() {
        for platform in ["darwin-arm64", "linux-x64", "win32-x64"] {
            let root = Dir::new();
            let prefix = root.join("prefix");
            let bundle = download(&root, "1.0.0", platform);
            let launcher = install_files(&bundle, &prefix, platform, &[]).unwrap();
            let other = root.join("other 100% & x");
            let other = install_files(&bundle, &other, platform, &[]).unwrap();
            let home = root.join("data");
            let plan = login::Plan::new(other.clone(), home.clone(), |_| None).unwrap();
            let manager = match platform {
                "win32-x64" => login::Manager::existing_task(&root, &plan),
                "darwin-arm64" => login::Manager::launchd(&root, 501),
                _ => login::Manager::systemd(&root.join("config")),
            };
            if platform != "win32-x64" {
                let installed = manager.install(&plan, |step| match step.args[0].as_str() {
                    "print" => Err("Could not find service".to_owned()),
                    _ => Ok(()),
                });
                installed.unwrap();
            }
            let saved = std::fs::read(&manager.file).unwrap();
            let untouched = |_: &login::Step| panic!("the other installation keeps its service");
            let refused = remove_service(&manager, || Ok(launcher.clone()), untouched).unwrap_err();
            assert!(refused.contains(&other.display().to_string()), "{refused}");
            uninstall_at(&prefix, &home, &manager, untouched)
                .await
                .unwrap();
            assert_eq!(std::fs::read(&manager.file).unwrap(), saved);
            assert!(!launcher.exists() && other.exists());
        }
    }

    #[tokio::test]
    async fn uninstall_keeps_the_service_file_and_programs_when_task_deletion_fails() {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let bundle = download(&root, "1.0.0", "win32-x64");
        let launcher = install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
        let home = root.join("data");
        let plan = login::Plan::new(launcher.clone(), home.clone(), |_| None).unwrap();
        let manager = login::Manager::existing_task(&root, &plan);
        let saved = std::fs::read(&manager.file).unwrap();
        let mut ran = Vec::new();
        let result = uninstall_at(&prefix, &home, &manager, |step| {
            ran.push(step.args[0].clone());
            if step.args[0] == "/Delete" {
                return Err("The task is not currently running.".to_owned());
            }
            Ok(())
        })
        .await;
        assert_eq!(ran, ["/End", "/Delete"]);
        assert!(result.is_err());
        assert_eq!(std::fs::read(&manager.file).unwrap(), saved);
        assert!(launcher.exists() && prefix.join("versions/state.json").exists());
    }

    #[tokio::test]
    async fn a_version_that_runs_by_hand_is_not_uninstalled() {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let bundle = download(&root, "1.0.0", "test-x64");
        install_files(&bundle, &prefix, "test-x64", &[]).unwrap();
        let manager = login::Manager::systemd(&root.join("config"));
        let info = prefix.join("versions/1.0.0_1/bundle-info");
        let running = std::fs::File::open(info).unwrap();
        running.lock_shared().unwrap();
        let refused = uninstall_at(&prefix, &root.join("data"), &manager, |_| {
            panic!("nothing is removed")
        })
        .await;
        assert!(refused.unwrap_err().contains("End `meta serve`"));
        assert!(program(&prefix, "meta").exists());
        drop(running);
        uninstall_at(&prefix, &root.join("data"), &manager, |_| Ok(()))
            .await
            .unwrap();
        assert!(!prefix.exists());
    }

    #[test]
    fn a_download_finds_its_t3_and_its_target() {
        assert_eq!(t3_platform("macos", "aarch64"), Ok("darwin-arm64"));
        assert_eq!(t3_platform("windows", "x86_64"), Ok("win32-x64"));
        assert!(t3_platform("linux", "riscv64").is_err());
        let usual = std::env::temp_dir().join("usual");
        let chosen = std::env::temp_dir().join("chosen").display().to_string();
        assert_eq!(
            download_options(&["--no-service"], Ok(usual.clone())),
            Ok((usual.clone(), false))
        );
        assert_eq!(
            download_options(&["--prefix", &chosen], Err("no home".to_owned())),
            Ok((PathBuf::from(&chosen), true))
        );
        assert_eq!(
            download_options(&[], Err("no home".to_owned())),
            Err("no home".to_owned())
        );
        for refused in [
            &["--prefix"][..],
            &["--prefix", "relative"],
            &["--prefix", &chosen, "--prefix", &chosen],
            &["--force"],
        ] {
            assert!(download_options(refused, Ok(usual.clone())).is_err());
        }
    }

    #[test]
    fn service_install_checks_both_homes_before_replacing_the_service() {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let bundle = download(&root, "1.0.0", "test-x64");
        install_files(&bundle, &prefix, "test-x64", &[]).unwrap();
        let installation = Installation::at(&prefix);
        let program = installation.program("1.0.0_1", "meta").unwrap();
        let manager = login::Manager::systemd(&root.join("config"));
        let old = root.join("old");
        let new = root.join("new");
        let lock = old.join("service.lock");
        put(&lock, "");
        let owner = std::fs::File::options().write(true).open(lock).unwrap();
        owner.try_lock().unwrap();
        assert!(install_service_at(&program, None, old.clone(), &manager, |_| Ok(())).is_err());
        assert!(!manager.file.exists());
        owner.unlock().unwrap();
        install_service_at(&program, None, old.clone(), &manager, |_| Ok(())).unwrap();
        owner.try_lock().unwrap();
        assert!(
            install_service_at(&program, None, old.clone(), &manager, |_| Err(
                "inactive".into()
            ))
            .is_err()
        );
        install_service_at(&program, None, old.clone(), &manager, |_| Ok(())).unwrap();
        drop(owner);
        let before = read(&manager.file);
        let refused = |reason: &str| {
            let error = install_service_at(&program, None, new.clone(), &manager, |_| {
                panic!("the service stays")
            })
            .unwrap_err();
            assert!(error.contains(reason), "{error}");
            assert_eq!(read(&manager.file), before);
            assert!(!new.exists());
        };
        let database = old.join("meta-harness.sqlite");
        put(&database, "unknown");
        refused("sqlite");
        std::fs::remove_file(database).unwrap();
        put(new.join("t3/userdata/statev2.sqlite"), "unknown");
        assert!(
            install_service_at(&program, None, new.clone(), &manager, |_| panic!(
                "the service stays"
            ))
            .is_err()
        );
        assert_eq!(read(&manager.file), before);
        std::fs::remove_file(new.join("t3/userdata/statev2.sqlite")).unwrap();
        install_service_at(&program, None, new.clone(), &manager, |_| {
            assert!(installation.hold().is_err());
            Ok(())
        })
        .unwrap();
        assert_eq!(
            manager.recorded_home(&installation.launcher()).unwrap(),
            Some(new)
        );
    }

    #[test]
    fn installation_checks_for_an_update_before_inspecting_data_or_stopping_the_task() {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let bundle = download(&root, "1.0.0", "win32-x64");
        install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
        let installation = Installation::at(&prefix);
        let program = installation.program("1.0.0_1", "meta").unwrap();
        let manager = login::Manager::systemd(&root.join("config"));
        let home = root.join("home");
        put(home.join("meta-harness.sqlite"), "unknown");
        let refused = |reason: &str| {
            let files = install_with(
                &bundle,
                &prefix,
                "win32-x64",
                true,
                || Ok(vec![home.clone()]),
                running_task(),
                |_, _, _| panic!("the task stays"),
            );
            let service = install_service_at(&program, None, home.clone(), &manager, |_| {
                panic!("the service stays")
            });
            for error in [files.unwrap_err(), service.unwrap_err()] {
                assert!(error.contains(reason), "{error}");
            }
            assert!(!manager.file.exists());
        };
        let held = installation.hold().unwrap();
        refused("Another");
        drop(held);
        refused("sqlite");
        put(
            prefix.join("versions/state.json"),
            r#"{"current":"1.0.0_1","update":{"to":"1.1.0_1","home":"/","databases":[],"phase":"trying"}}"#,
        );
        refused("interrupted");
    }

    #[test]
    fn a_windows_service_that_cannot_start_recovers_only_under_the_installation_lock() {
        for (blocked, restart, interrupted) in [
            (false, true, false),
            (false, false, false),
            (true, false, false),
            (false, true, true),
        ] {
            let root = Dir::new();
            let bundle = download(&root, "1.0.0", "win32-x64");
            let prefix = root.join("prefix");
            let installation = Installation::at(&prefix);
            install_files(
                &download(&root, "0.9.0", "win32-x64"),
                &prefix,
                "win32-x64",
                &[],
            )
            .unwrap();
            let mut held = None;
            let mut ran = Vec::new();
            let result = install_with(
                &bundle,
                &prefix,
                "win32-x64",
                true,
                || Ok(vec![]),
                running_task(),
                |program, args, _| {
                    ran.push(args[0].to_owned());
                    match args[0] {
                        "/End" => Ok(true),
                        "service" => {
                            assert_eq!(program, installation.program("1.0.0_1", "meta").unwrap());
                            if interrupted {
                                return Ok(false);
                            }
                            if blocked {
                                held = Some(installation.hold().unwrap());
                            }
                            Err(std::io::Error::other("installer unavailable"))
                        }
                        "/Run" => {
                            assert!(installation.hold().is_err());
                            assert_eq!(installation.state().unwrap().unwrap().current, "0.9.0_1");
                            Ok(restart)
                        }
                        _ => unreachable!(),
                    }
                },
            );
            let error = result.unwrap_err();
            if !interrupted {
                assert!(error.contains("installer unavailable"), "{error}");
            }
            if blocked {
                assert_eq!(ran, ["/End", "service"]);
                assert!(error.contains("Another"), "{error}");
            } else {
                assert_eq!(ran, ["/End", "service", "/Run"]);
            }
            assert_eq!(error.contains("previous task"), !restart, "{error}");
        }
    }

    #[test]
    fn windows_recovery_rechecks_selection_and_data_before_restarting() {
        for changed in ["selection", "data", "task"] {
            let root = Dir::new();
            let prefix = root.join("prefix");
            let bundle = download(&root, "1.0.0", "win32-x64");
            let home = root.join("home");
            install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
            let ended = std::cell::Cell::new(false);
            let failed = install_with(
                &bundle,
                &prefix,
                "win32-x64",
                true,
                || Ok(vec![home.clone()]),
                |_| {
                    let mut live = task(!ended.get());
                    if changed == "task" && ended.get() {
                        live.arguments.push_str(" --home elsewhere");
                    }
                    Ok((None, Some(live)))
                },
                |_, args, _| match args[0] {
                    "/End" => {
                        ended.set(true);
                        Ok(true)
                    }
                    "service" => {
                        if changed == "selection" {
                            put(
                                prefix.join("versions/state.json"),
                                r#"{"current":"2.0.0_1"}"#,
                            );
                        } else if changed == "data" {
                            put(home.join("meta-harness.sqlite"), "unknown");
                        }
                        Err(std::io::Error::other("service refused"))
                    }
                    _ => panic!("a changed installation cannot be started"),
                },
            );
            let error = failed.unwrap_err();
            assert!(
                error.contains("previous task") && error.contains("service refused"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_windows_download_stops_the_task_installs_then_starts_the_service_or_the_old_task() {
        let root = Dir::new();
        let bundle = download(&root, "1.0.0", "win32-x64");
        let prefix = root.join("prefix");
        install_files(
            &download(&root, "0.9.0", "win32-x64"),
            &prefix,
            "win32-x64",
            &[],
        )
        .unwrap();
        let attempt = |service: bool, homes: &[PathBuf], answer: bool| {
            let mut ran = Vec::new();
            let active = std::cell::Cell::new(true);
            let run = |program: &Path, args: &[&str], _: bool| {
                let name = program.file_name().unwrap().to_string_lossy();
                assert_eq!(
                    Installation::at(&prefix).hold().is_err(),
                    name == "schtasks"
                );
                ran.push(format!("{name} {}", args.join(" ")));
                active.set(name != "schtasks" && !answer);
                Ok(answer || name == "schtasks")
            };
            let result = install_with(
                &bundle,
                &prefix,
                "win32-x64",
                service,
                || Ok(homes.to_vec()),
                |_| Ok((None, Some(task(active.get())))),
                run,
            );
            (result, ran)
        };
        let end = "schtasks /End /TN Meta-Harness".to_owned();
        let start = "schtasks /Run /TN Meta-Harness".to_owned();
        let service = format!("meta{} service install", std::env::consts::EXE_SUFFIX);
        assert_eq!(
            attempt(true, &[], true),
            (
                Ok(()),
                vec![end.clone(), format!("{service} --from 0.9.0_1")]
            )
        );
        assert_eq!(
            attempt(false, &[], true),
            (Ok(()), vec![end.clone(), start.clone()])
        );
        let (failed, ran) = attempt(true, &[], false);
        assert!(failed.unwrap_err().contains("--no-service"));
        assert_eq!(ran, [end.clone(), format!("{service} --from 1.0.0_2")]);
        let (refused, ran) = attempt(true, &[prefix.join("versions/data")], true);
        assert!(refused.is_err());
        assert!(ran.is_empty());

        let mut ran = Vec::new();
        let failed = install_with(
            &bundle,
            &prefix,
            "win32-x64",
            true,
            || Ok(vec![]),
            running_task(),
            |task, args, _| {
                if args[0] == "/End" {
                    std::fs::remove_file(program(&bundle, "liq")).unwrap();
                }
                ran.push(format!("{} {}", task.display(), args.join(" ")));
                Ok(true)
            },
        );
        assert!(failed.is_err());
        assert_eq!(ran, [end, start]);

        download(&root, "1.0.0", "win32-x64");
        let failed = install_with(
            &bundle,
            &prefix,
            "win32-x64",
            false,
            || Ok(vec![]),
            running_task(),
            |_, args, _| match args[0] {
                "/Run" => Err(std::io::Error::other("restart unavailable")),
                _ => Ok(true),
            },
        );
        assert!(failed.unwrap_err().contains("restart unavailable"));
        let installation = Installation::at(&prefix);
        let current = installation.state().unwrap().unwrap().current;
        std::fs::remove_file(installation.program(&current, "meta").unwrap()).unwrap();
        let (refused, ran) = attempt(false, &[], true);
        assert!(refused.unwrap_err().contains("not installed") && ran.is_empty());
    }
}
