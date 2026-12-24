use std::path::{Path, PathBuf};
use std::time::Duration;

use meta_harness_core::{default_home, settle, t3_version};
use meta_harness_launcher::{Installation, bundle_info, is_program, real_place, this_program};

use crate::USAGE;
use crate::login;

const NOTICES: [&str; 3] = ["LICENSE", "LICENSE-t3code", "THIRD_PARTY_NOTICES.md"];
const SERVICE_STOPS: Duration = Duration::from_secs(30);
const RUNS_BY_HAND: &str = "Meta-Harness still runs, but not as the login service, so its files \
    stay. End `meta serve` with Ctrl-C where it runs, then uninstall again.";
const PROGRAMS: [&str; 3] = ["liq", "meta", "meta-launcher"];

pub fn install_files(
    bundle: &Path,
    prefix: &Path,
    platform: &str,
    homes: &[PathBuf],
) -> Result<PathBuf, String> {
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
    if let Some(data) = data_in_installation(prefix, homes) {
        return Err(format!(
            "The data folder {} lies in the installation that an upgrade replaces, so nothing was \
             changed. Move it outside {}, set META_HARNESS_HOME to its new place and install again.",
            data.display(),
            prefix.display()
        ));
    }
    Installation::at(prefix).install(bundle)
}

pub(crate) fn may_serve() -> Result<(), String> {
    let program = this_program()?;
    Installation::of_version(&program)
        .map_or(Ok(()), |installation| installation.may_serve(&program))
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
    let platform = t3_platform(std::env::consts::OS, std::env::consts::ARCH)?;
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
    let platform = t3_platform(std::env::consts::OS, std::env::consts::ARCH)?;
    let bundle = std::env::current_exe()
        .map_err(|e| format!("Could not find this program: {e}"))?
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or("meta install runs from the bin folder of an unpacked download.")?;
    let homes: Vec<PathBuf> = std::iter::once(default_home()?)
        .chain(login::Manager::current()?.recorded_home()?)
        .collect();
    install_with(
        &bundle,
        &prefix,
        platform,
        service,
        &homes,
        |program, args, quiet| {
            let mut command = std::process::Command::new(program);
            command.args(args);
            if quiet {
                command.output().map(|output| output.status.success())
            } else {
                command.status().map(|status| status.success())
            }
        },
    )
}

fn install_with(
    bundle: &Path,
    prefix: &Path,
    platform: &str,
    service: bool,
    homes: &[PathBuf],
    mut run: impl FnMut(&Path, &[&str], bool) -> std::io::Result<bool>,
) -> Result<(), String> {
    let schtasks = Path::new("schtasks");
    let ended = platform == "win32-x64"
        && run(schtasks, &["/End", "/TN", "Meta-Harness"], true).unwrap_or(false);
    let installed = install_files(bundle, prefix, platform, homes);
    if ended && (installed.is_err() || !service) {
        let _ = run(schtasks, &["/Run", "/TN", "Meta-Harness"], true);
    }
    let program = installed?;
    if service
        && !run(&program, &["service", "install"], false)
            .map_err(|e| format!("Could not run {}: {e}", program.display()))?
    {
        return Err(format!(
            "the files are installed in {}, but the login service did not start; \
             --no-service installs without it",
            prefix.display()
        ));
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

pub(crate) fn install_service(home: PathBuf) -> Result<(), String> {
    let program = installation()?.launcher();
    let plan = login::Plan::new(program, home, |name| std::env::var(name).ok())?;
    login::Manager::current()?.install(&plan, run_step)?;
    println!("Installed the Meta-Harness login service.");
    if cfg!(target_os = "linux") && !lingering() {
        eprintln!(
            "meta: Meta-Harness stops when you log out. To keep it running, an administrator \
             runs once: sudo loginctl enable-linger \"$(id -un)\""
        );
    }
    Ok(())
}

fn lingering() -> bool {
    let user = std::env::var("USER").unwrap_or_default();
    std::process::Command::new("loginctl")
        .args(["show-user", &user, "--property=Linger"])
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() == "Linger=yes")
}

pub(crate) fn remove_login_service() -> Result<(), String> {
    remove_service(&login::Manager::current()?, run_step)
}

fn remove_service(
    manager: &login::Manager,
    run: impl FnMut(&login::Step) -> Result<(), String>,
) -> Result<(), String> {
    for failure in manager.uninstall(run)? {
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
    let served = manager.recorded_home()?;
    let homes: Vec<PathBuf> = std::iter::once(home.to_path_buf())
        .chain(served.clone())
        .collect();
    if let Some(data) = data_in_installation(prefix, &homes) {
        return Err(format!(
            "The data folder {} lies in the installation that uninstall removes, so nothing was \
             removed. Move it outside {}, set META_HARNESS_HOME to its new place, run `meta \
             service install` and then uninstall again.",
            data.display(),
            prefix.display()
        ));
    }
    let held = Installation::at(prefix).hold()?;
    held.check_removal()?;
    if served.is_none() && held.runs(Duration::ZERO)? {
        return Err(RUNS_BY_HAND.to_owned());
    }
    remove_service(manager, run)?;
    if held.runs(SERVICE_STOPS)? {
        return Err(RUNS_BY_HAND.to_owned());
    }
    if let Some(served) = served.filter(|served| served.is_dir()) {
        settle(&served).await.map_err(|error| {
            format!("{error} The login service is removed, but its files stay. Uninstall again.")
        })?;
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
    let output = std::process::Command::new(step.program)
        .args(&step.args)
        .output()
        .map_err(|e| format!("Could not run {}: {e}", step.program))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{} {} failed: {}",
            step.program,
            step.args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Dir, put, put_program, read};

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
        let outside = root.join("data");
        let refused = uninstall_at(&prefix, &outside, &manager, |_| Ok(()))
            .await
            .unwrap_err();
        assert!(refused.contains("nothing was"), "{refused}");
        assert!(program.exists() && manager.file.exists());
        manager.install(&plan(outside.clone()), |_| Ok(())).unwrap();
        put(outside.join("meta-harness.sqlite"), "data");
        std::fs::remove_dir(&inside).unwrap();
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
    fn a_windows_download_stops_the_task_installs_then_starts_the_service_or_the_old_task() {
        let root = Dir::new();
        let bundle = download(&root, "1.0.0", "win32-x64");
        let prefix = root.join("prefix");
        let attempt = |service: bool, homes: &[PathBuf], answer: bool| {
            let mut ran = Vec::new();
            let run = |program: &Path, args: &[&str], _: bool| {
                let name = program.file_name().unwrap().to_string_lossy();
                ran.push(format!("{name} {}", args.join(" ")));
                Ok(answer || name == "schtasks")
            };
            let result = install_with(&bundle, &prefix, "win32-x64", service, homes, run);
            (result, ran)
        };
        let end = "schtasks /End /TN Meta-Harness".to_owned();
        let start = "schtasks /Run /TN Meta-Harness".to_owned();
        let service = format!("meta{} service install", std::env::consts::EXE_SUFFIX);
        assert_eq!(
            attempt(true, &[], true),
            (Ok(()), vec![end.clone(), service.clone()])
        );
        assert_eq!(
            attempt(false, &[], true),
            (Ok(()), vec![end.clone(), start.clone()])
        );
        let (failed, ran) = attempt(true, &[], false);
        assert!(failed.unwrap_err().contains("--no-service"));
        assert_eq!(ran, [end.clone(), service]);
        let (refused, ran) = attempt(true, &[prefix.join("versions/data")], true);
        assert!(refused.is_err());
        assert_eq!(ran, [end, start]);
    }
}
