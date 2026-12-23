use std::path::{Path, PathBuf};

use meta_harness_core::{default_home, t3_version};

use crate::login;
use crate::{USAGE, ignore_missing};

const PROGRAMS: [&str; 2] = ["liq", "meta"];
const NOTICES: [&str; 3] = ["LICENSE", "LICENSE-t3code", "THIRD_PARTY_NOTICES.md"];
const LIQ_COPY: &str = "liq";
const MOVE_TRIES: u32 = 60;
const MOVE_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

pub fn bundle_info(bundle: &Path) -> Result<(String, String), String> {
    let text = std::fs::read_to_string(bundle.join("bundle-info")).map_err(|_| {
        "missing bundle-info; run meta install from an unpacked download".to_owned()
    })?;
    match text.lines().collect::<Vec<_>>()[..] {
        [version, target] if !version.is_empty() && !target.is_empty() => {
            Ok((version.to_owned(), target.to_owned()))
        }
        _ => Err("invalid bundle-info".to_owned()),
    }
}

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
    let programs = PROGRAMS.map(executable);
    let source_lib = bundle.join("lib").join("meta-harness");
    let t3: Vec<PathBuf> = std::fs::read_dir(&source_lib)
        .map_err(|_| format!("download lacks lib/meta-harness for {platform}"))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_dir()
                && path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().ends_with(&format!("-{platform}")))
        })
        .collect();
    let [t3_source] = &t3[..] else {
        return Err(format!("download lacks one T3 Code folder for {platform}"));
    };
    for needed in programs
        .iter()
        .map(|program| bundle.join("bin").join(program))
        .chain(NOTICES.iter().map(|name| bundle.join(name)))
    {
        if !needed.is_file() {
            return Err(format!("download lacks {}", needed.display()));
        }
    }
    if let Some(data) = data_in_installation(prefix, homes) {
        return Err(format!(
            "The data folder {} lies in the installation that an upgrade replaces, so nothing was \
             changed. Move it outside {}, set META_HARNESS_HOME to its new place and install again.",
            data.display(),
            prefix.display()
        ));
    }
    let lib = prefix.join("lib").join("meta-harness");
    let bin = prefix.join("bin");
    let (liq, new_liq) = (
        executable("liq"),
        bundle.join("bin").join(executable("liq")),
    );
    let there = bin.join(&liq);
    if there.symlink_metadata().is_ok()
        && !same_file(&there, &lib.join(LIQ_COPY))
        && !same_file(&there, &new_liq)
    {
        return Err(format!(
            "Meta-Harness did not install {}, so nothing was changed. Move it elsewhere or pass \
             another --prefix.",
            there.display()
        ));
    }
    let share = prefix.join("share").join("meta-harness");
    for folder in [&lib, &bin, &share] {
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("Could not create {}: {e}", folder.display()))?;
    }
    let lock_file = lib.join(".install.lock");
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_file)
        .map_err(|e| format!("Could not open {}: {e}", lock_file.display()))?;
    lock.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => format!(
            "Another Meta-Harness installation runs in {}; wait for it to finish, then install again.",
            prefix.display()
        ),
        std::fs::TryLockError::Error(error) => {
            format!("Could not lock {}: {error}", lock_file.display())
        }
    })?;
    let name = t3_source.file_name().unwrap_or_default();
    let stage = lib.join(format!(".{}.install", name.to_string_lossy()));
    let _ = std::fs::remove_dir_all(&stage);
    copy_tree(t3_source, &stage)?;
    let liq_stage = lib.join(".liq.install");
    std::fs::copy(&new_liq, &liq_stage)
        .map_err(|e| format!("Could not copy {}: {e}", new_liq.display()))?;
    let mut placed = Vec::new();
    for name in &programs {
        let aside = lib.join(format!(".{name}.old"));
        let program = bin.join(name);
        if let Err(error) = place(&bundle.join("bin").join(name), program, aside, &mut placed) {
            return Err(put_back(&stage, placed, &error));
        }
    }
    let installed = lib.join(name);
    let aside = lib.join(format!(".{}.old", name.to_string_lossy()));
    let _ = std::fs::remove_dir_all(&aside);
    if installed.exists() {
        let mut tries = 0;
        while let Err(error) = std::fs::rename(&installed, &aside) {
            tries += 1;
            if tries >= MOVE_TRIES {
                let error = format!(
                    "The running Meta-Harness still holds {} ({error}). Stop it with `meta \
                     service uninstall` and install again.",
                    installed.display()
                );
                return Err(put_back(&stage, placed, &error));
            }
            std::thread::sleep(MOVE_WAIT);
        }
    }
    if let Err(error) = std::fs::rename(&stage, &installed) {
        let error = format!("Could not place {}: {error}.", installed.display());
        placed.push(Placed {
            program: installed,
            previous: aside.exists().then_some(aside),
        });
        return Err(put_back(&stage, placed, &error));
    }
    std::fs::rename(&liq_stage, lib.join(LIQ_COPY))
        .map_err(|e| format!("Could not note the installed {liq}: {e}"))?;
    for notice in NOTICES {
        std::fs::copy(bundle.join(notice), share.join(notice))
            .map_err(|e| format!("Could not install {notice}: {e}"))?;
    }
    for old in std::fs::read_dir(&lib)
        .map_err(|e| format!("Could not read {}: {e}", lib.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
    {
        let leftover = old.file_name().is_some_and(|n| {
            let n = n.to_string_lossy();
            n.starts_with("t3-")
                || n.starts_with(".t3-")
                || (n.starts_with('.') && n.ends_with(".old"))
        });
        if leftover && old != installed {
            let _ = remove(&old);
        }
    }
    Ok(bin.join(executable("meta")))
}

fn executable(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

struct Placed {
    program: PathBuf,
    previous: Option<PathBuf>,
}

fn same_file(one: &Path, other: &Path) -> bool {
    let read = |path: &Path| {
        let kind = path.symlink_metadata().ok()?.file_type();
        kind.is_file().then(|| std::fs::read(path).ok()).flatten()
    };
    matches!((read(one), read(other)), (Some(one), Some(other)) if one == other)
}

fn remove(path: &Path) -> std::io::Result<()> {
    ignore_missing(if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    })
}

fn place(
    from: &Path,
    program: PathBuf,
    aside: PathBuf,
    placed: &mut Vec<Placed>,
) -> Result<(), String> {
    let kept = program.exists();
    if kept {
        let _ = std::fs::remove_file(&aside);
        std::fs::rename(&program, &aside).map_err(|e| {
            format!(
                "Could not move the running {} aside: {e}.",
                program.display()
            )
        })?;
    }
    let copied = std::fs::copy(from, &program)
        .map(|_| ())
        .map_err(|e| format!("Could not install {}: {e}.", program.display()));
    placed.push(Placed {
        program,
        previous: kept.then_some(aside),
    });
    copied
}

fn put_back(stage: &Path, placed: Vec<Placed>, error: &str) -> String {
    let _ = std::fs::remove_dir_all(stage);
    let mut left = Vec::new();
    for Placed { program, previous } in placed.into_iter().rev() {
        let removed = remove(&program);
        let failed = match &previous {
            Some(previous) => std::fs::rename(previous, &program),
            None => removed,
        };
        if let Err(error) = failed {
            left.push(match previous {
                Some(previous) => format!(
                    "The earlier {} is now {} ({error}).",
                    program.display(),
                    previous.display()
                ),
                None => format!("The new {} stays there ({error}).", program.display()),
            });
        }
    }
    if left.is_empty() {
        format!("{error} Nothing was replaced.")
    } else {
        format!(
            "{error} Not everything could be put back. {}",
            left.join(" ")
        )
    }
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("Could not create {}: {e}", to.display()))?;
    for entry in
        std::fs::read_dir(from).map_err(|e| format!("Could not read {}: {e}", from.display()))?
    {
        let entry = entry.map_err(|e| format!("Could not read {}: {e}", from.display()))?;
        let kind = entry
            .file_type()
            .map_err(|e| format!("Could not read {}: {e}", entry.path().display()))?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &target)
                .map_err(|e| format!("Could not copy {}: {e}", entry.path().display()))?;
        }
    }
    Ok(())
}

fn prefix() -> Result<PathBuf, String> {
    let program = std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .map_err(|e| format!("Could not find this program: {e}"))?;
    prefix_of(&program)
}

fn prefix_of(program: &Path) -> Result<PathBuf, String> {
    program
        .parent()
        .filter(|bin| bin.ends_with("bin"))
        .and_then(Path::parent)
        .filter(|prefix| prefix.join("lib/meta-harness").is_dir())
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("{} is not an installed meta.", program.display()))
}

fn t3_platform(os: &str, arch: &str) -> Result<&'static str, String> {
    match (os, arch) {
        ("macos", "aarch64") => Ok("darwin-arm64"),
        ("linux", "x86_64") => Ok("linux-x64"),
        ("windows", "x86_64") => Ok("win32-x64"),
        (os, arch) => Err(format!("Meta-Harness has no T3 Code for {os} {arch}.")),
    }
}

fn t3_in(prefix: &Path, platform: &str) -> PathBuf {
    prefix
        .join("lib/meta-harness")
        .join(format!("t3-{}-{platform}", t3_version()))
        .join(format!("t3{}", std::env::consts::EXE_SUFFIX))
}

pub(crate) fn installed_t3() -> Result<PathBuf, String> {
    let platform = t3_platform(std::env::consts::OS, std::env::consts::ARCH)?;
    let prefix = prefix().map_err(|e| {
        format!(
            "{e} For a build that is not installed, set META_HARNESS_T3 to its T3 Code program."
        )
    })?;
    Ok(t3_in(&prefix, platform))
}

fn download_options(
    args: &[&str],
    local: Option<std::ffi::OsString>,
) -> Result<(PathBuf, bool), String> {
    let (mut prefix, mut service) = (None, true);
    let mut rest = args;
    while let Some((flag, more)) = rest.split_first() {
        rest = match (*flag, more) {
            ("--prefix", [path, after @ ..]) => {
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
    let prefix = match prefix {
        Some(prefix) => prefix,
        None => PathBuf::from(local.ok_or("LOCALAPPDATA is not set; pass --prefix.")?)
            .join("Programs")
            .join("Meta-Harness"),
    };
    Ok((prefix, service))
}

pub(crate) fn install_download(args: &[&str]) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("On macOS and Linux, run install.sh from the download.".to_owned());
    }
    let (prefix, service) = download_options(args, std::env::var_os("LOCALAPPDATA"))?;
    let bundle = std::env::current_exe()
        .map_err(|e| format!("Could not find this program: {e}"))?
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or("meta install runs from the bin folder of an unpacked download.")?;
    let homes: Vec<PathBuf> = std::iter::once(default_home()?)
        .chain(login::Manager::current()?.recorded_home()?)
        .collect();
    install_with(&bundle, &prefix, service, &homes, |program, args, quiet| {
        let mut command = std::process::Command::new(program);
        command.args(args);
        if quiet {
            command.output().map(|output| output.status.success())
        } else {
            command.status().map(|status| status.success())
        }
    })
}

fn install_with(
    bundle: &Path,
    prefix: &Path,
    service: bool,
    homes: &[PathBuf],
    mut run: impl FnMut(&Path, &[&str], bool) -> std::io::Result<bool>,
) -> Result<(), String> {
    let schtasks = Path::new("schtasks");
    let ended = run(schtasks, &["/End", "/TN", "Meta-Harness"], true).unwrap_or(false);
    let installed = install_files(bundle, prefix, "win32-x64", homes);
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
    println!(
        "Add {} to your PATH to run meta from any folder.",
        prefix.join("bin").display()
    );
    Ok(())
}

pub(crate) fn install_service(home: PathBuf) -> Result<(), String> {
    let program = prefix()?.join("bin").join(executable("meta"));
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
    let resolved = |path: PathBuf| path.canonicalize().unwrap_or(path);
    home == prefix
        || ["lib/meta-harness", "share/meta-harness"]
            .iter()
            .any(|folder| home.starts_with(resolved(prefix.join(folder))))
}

fn data_in_installation(prefix: &Path, homes: &[PathBuf]) -> Option<PathBuf> {
    homes
        .iter()
        .find(|home| {
            let target = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
            removes_data(prefix, &target)
        })
        .cloned()
}

pub(crate) fn uninstall() -> Result<(), String> {
    let manager = login::Manager::current()?;
    uninstall_at(&prefix()?, &default_home()?, &manager, run_step)
}

fn uninstall_at(
    prefix: &Path,
    home: &Path,
    manager: &login::Manager,
    run: impl FnMut(&login::Step) -> Result<(), String>,
) -> Result<(), String> {
    let homes: Vec<PathBuf> = std::iter::once(home.to_path_buf())
        .chain(manager.recorded_home()?)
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
    remove_service(manager, run)?;
    remove_installation(prefix)?;
    println!(
        "Meta-Harness is uninstalled; its data stays in {}.",
        home.display()
    );
    Ok(())
}

fn remove_installation(prefix: &Path) -> Result<(), String> {
    let liq = prefix.join("bin").join(executable("liq"));
    let ours = same_file(&liq, &prefix.join("lib/meta-harness").join(LIQ_COPY));
    if !ours && liq.symlink_metadata().is_ok() {
        println!("Meta-Harness did not install {}; it stays.", liq.display());
    }
    for folder in [
        prefix.join("lib/meta-harness"),
        prefix.join("share/meta-harness"),
    ] {
        ignore_missing(std::fs::remove_dir_all(&folder))
            .map_err(|e| format!("Could not remove {}: {e}", folder.display()))?;
    }
    let meta = executable("meta");
    let old = format!("{meta}.old");
    for name in ours
        .then(|| executable("liq"))
        .into_iter()
        .chain([meta, old])
    {
        let path = prefix.join("bin").join(&name);
        let removed = std::fs::remove_file(&path).or_else(|error| {
            let aside = std::env::temp_dir()
                .join(format!("meta-uninstalled-{}-{name}", std::process::id()));
            if cfg!(windows) && path.is_file() && std::fs::rename(&path, &aside).is_ok() {
                Ok(())
            } else {
                Err(error)
            }
        });
        ignore_missing(removed).map_err(|e| format!("Could not remove {}: {e}", path.display()))?;
    }
    for folder in [
        prefix.join("bin"),
        prefix.join("lib"),
        prefix.join("share"),
        prefix.to_owned(),
    ] {
        let _ = std::fs::remove_dir(folder);
    }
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
    use crate::testing::{Dir, put, read};

    #[test]
    fn install_refuses_data_in_the_installation_and_replaces_an_older_t3() {
        let root = Dir::new();
        let bundle = root.join("bundle");
        let meta = executable("meta");
        put(
            bundle.join("lib/meta-harness/t3-0.1.11-test-x64/index.html"),
            "t3",
        );
        put(bundle.join("bin").join(&meta), "new meta");
        let liq = executable("liq");
        for notice in NOTICES {
            put(bundle.join(notice), notice);
        }
        put(bundle.join("bundle-info"), "1.0.0\ntest-x64\n");
        let whole = root.join("whole");
        let lacking = install_files(&bundle, &whole, "test-x64", &[]).unwrap_err();
        let missing = bundle.join("bin").join(&liq);
        assert_eq!(lacking, format!("download lacks {}", missing.display()));
        assert!(!whole.exists());
        put(missing, "new liq");
        let prefix = root.join("prefix");
        std::fs::create_dir_all(prefix.join("lib/meta-harness/t3-0.1.9-test-x64")).unwrap();
        put(prefix.join("bin").join(&meta), "old meta");
        let data = prefix.join("lib/meta-harness/t3-user-data");
        put(data.join("meta-harness.sqlite"), "data");
        assert!(install_files(&bundle, &prefix, "other-x64", &[]).is_err());
        assert!(install_files(&bundle, &prefix, "test-x64", std::slice::from_ref(&data)).is_err());
        assert_eq!(read(prefix.join("bin").join(&meta)), "old meta");
        assert!(data.join("meta-harness.sqlite").exists());
        let lock = std::fs::File::create(prefix.join("lib/meta-harness/.install.lock")).unwrap();
        lock.lock().unwrap();
        let busy = install_files(&bundle, &prefix, "test-x64", &[]).unwrap_err();
        assert!(busy.contains("Another"), "{busy}");
        drop(lock);
        assert_eq!(
            read(install_files(&bundle, &prefix, "test-x64", &[]).unwrap()),
            "new meta"
        );
        assert!(!prefix.join("lib/meta-harness/t3-0.1.9-test-x64").exists());
        for text in ["new liq", "newer liq"] {
            put(bundle.join("bin").join(&liq), text);
            install_files(&bundle, &prefix, "test-x64", &[]).unwrap();
            assert_eq!(read(prefix.join("bin").join(&liq)), text);
        }
        let entries = |folder: PathBuf| {
            let entries = std::fs::read_dir(folder).unwrap();
            let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name()).collect();
            names.sort();
            names
        };
        assert_eq!(entries(prefix.join("bin")), [&*liq, &*meta]);
        let kept = [".install.lock", "liq", "t3-0.1.11-test-x64"];
        assert_eq!(entries(prefix.join("lib/meta-harness")), kept);
    }

    #[test]
    fn a_liq_that_meta_harness_did_not_install_stays_as_it_is() {
        let root = Dir::new();
        let bundle = root.join("bundle");
        let (meta, liq) = (executable("meta"), executable("liq"));
        put(bundle.join("lib/meta-harness/t3-1-test-x64/t3"), "t3");
        for file in NOTICES {
            put(bundle.join(file), file);
        }
        put(bundle.join("bin").join(&meta), "meta");
        put(bundle.join("bin").join(&liq), "liq");
        put(bundle.join("bundle-info"), "1.0.0\ntest-x64\n");
        let prefix = root.join("prefix");
        let bin = prefix.join("bin");
        let old = bin.join(format!("{liq}.old"));
        put(bin.join(&liq), "someone's liq");
        put(&old, "someone's old liq");
        let refused = install_files(&bundle, &prefix, "test-x64", &[]).unwrap_err();
        assert!(refused.contains("did not install"), "{refused}");
        assert_eq!(read(bin.join(&liq)), "someone's liq");
        assert!(!prefix.join("lib").exists() && !bin.join(&meta).exists());

        std::fs::remove_file(bin.join(&liq)).unwrap();
        install_files(&bundle, &prefix, "test-x64", &[]).unwrap();
        put(bundle.join("bin").join(&liq), "next liq");
        install_files(&bundle, &prefix, "test-x64", &[]).unwrap();
        assert_eq!(read(bin.join(&liq)), "next liq");
        put(bin.join(&liq), "someone's liq");
        remove_installation(&prefix).unwrap();
        assert_eq!(read(bin.join(&liq)), "someone's liq");
        assert_eq!(read(&old), "someone's old liq");
        assert!(!bin.join(&meta).exists() && !prefix.join("lib").exists());
    }

    #[test]
    fn a_program_that_cannot_be_installed_leaves_every_old_one_in_place_or_says_where_it_is() {
        let root = Dir::new();
        let (bin, stage) = (root.join("bin"), root.join("stage"));
        let old = |name: &str| root.join(format!(".{name}.old"));
        let attempt = |undo_fails: bool| {
            put(bin.join("liq"), "old liq");
            put(bin.join("meta"), "old meta");
            put(root.join("new"), "new liq");
            let mut placed = Vec::new();
            place(&root.join("new"), bin.join("liq"), old("liq"), &mut placed).unwrap();
            assert_eq!(read(bin.join("liq")), "new liq");
            let missing = root.join("missing");
            let failed = place(&missing, bin.join("meta"), old("meta"), &mut placed);
            if undo_fails {
                std::fs::rename(old("liq"), root.join("lost")).unwrap();
            }
            put_back(&stage, placed, &failed.unwrap_err())
        };
        let told = attempt(false);
        assert!(told.ends_with("Nothing was replaced."), "{told}");
        assert_eq!(read(bin.join("liq")), "old liq");
        assert_eq!(read(bin.join("meta")), "old meta");
        let told = attempt(true);
        let where_it_is = format!(
            "The earlier {} is now {}",
            bin.join("liq").display(),
            old("liq").display()
        );
        assert!(told.contains(&where_it_is), "{told}");
        assert!(!told.contains("Nothing was replaced"), "{told}");
        assert_eq!(read(bin.join("meta")), "old meta");
    }

    #[test]
    fn uninstall_never_removes_data_or_a_folder_in_the_program_s_place() {
        let prefix = Dir::new();
        let program = executable("meta");
        put(prefix.join("bin").join(&program), "meta");
        put(prefix.join("bin").join(format!("{program}.old")), "old");
        put(prefix.join("bin").join(executable("liq")), "liq");
        put(prefix.join("lib/meta-harness/liq"), "liq");
        remove_installation(&prefix).unwrap();
        assert!(!prefix.exists());
        let kept = prefix
            .join("bin")
            .join(format!("{program}.old"))
            .join("notes.txt");
        put(&kept, "notes");
        assert!(remove_installation(&prefix).is_err());
        assert_eq!(read(&kept), "notes");
        let root = Path::new("/opt/mh");
        for (home, refused) in [
            ("/opt/mh/lib/meta-harness/data", true),
            ("/opt/mh/share/meta-harness", true),
            ("/opt/mh", true),
            ("/opt/mh/lib/meta-harness-data", false),
            ("/home/p/.meta-harness", false),
        ] {
            assert_eq!(removes_data(root, Path::new(home)), refused, "{home}");
        }
        let inside = PathBuf::from("/opt/mh/lib/meta-harness/data");
        let homes = [PathBuf::from("/home/p"), inside.clone()];
        assert_eq!(data_in_installation(root, &homes), Some(inside));
    }

    #[test]
    fn uninstall_keeps_a_data_folder_inside_the_installation_and_otherwise_removes_all_but_data() {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let program = prefix.join("bin").join(executable("meta"));
        put(&program, "meta");
        put(prefix.join("lib/meta-harness/t3/t3"), "t3");
        let manager = login::Manager::systemd(&root.join("config"));
        let plan = |home: PathBuf| login::Plan::new(program.clone(), home, |_| None).unwrap();
        let inside = prefix.join("lib/meta-harness/data");
        manager.install(&plan(inside), |_| Ok(())).unwrap();
        let outside = root.join("data");
        let refused = uninstall_at(&prefix, &outside, &manager, |_| Ok(())).unwrap_err();
        assert!(refused.contains("nothing was"), "{refused}");
        assert!(program.exists() && manager.file.exists());
        manager.install(&plan(outside.clone()), |_| Ok(())).unwrap();
        put(outside.join("meta-harness.sqlite"), "data");
        uninstall_at(&prefix, &outside, &manager, |_| Ok(())).unwrap();
        assert!(!prefix.exists() && !manager.file.exists());
        assert!(outside.join("meta-harness.sqlite").exists());
    }

    #[test]
    fn an_installed_meta_finds_its_prefix_and_t3_and_a_download_its_target() {
        let root = Dir::new();
        let program = root.join("bin/meta");
        assert!(prefix_of(&program).is_err());
        std::fs::create_dir_all(root.join("lib/meta-harness")).unwrap();
        assert_eq!(prefix_of(&program), Ok(root.to_path_buf()));
        assert!(prefix_of(&root.join("other/meta")).is_err());
        assert_eq!(t3_platform("macos", "aarch64"), Ok("darwin-arm64"));
        assert_eq!(t3_platform("windows", "x86_64"), Ok("win32-x64"));
        assert!(t3_platform("linux", "riscv64").is_err());
        let t3 = t3_in(&root, "linux-x64");
        assert!(
            t3.starts_with(root.join(format!("lib/meta-harness/t3-{}-linux-x64", t3_version())))
        );
        let local = Some(std::ffi::OsString::from("C:/Users/p/AppData/Local"));
        let (prefix, service) = download_options(&["--no-service"], local).unwrap();
        assert_eq!(
            prefix,
            Path::new("C:/Users/p/AppData/Local/Programs/Meta-Harness")
        );
        assert!(!service);
        let chosen = download_options(&["--prefix", "D:/mh"], None).unwrap();
        assert_eq!(chosen, (PathBuf::from("D:/mh"), true));
        assert!(download_options(&[], None).is_err());
        assert!(download_options(&["--prefix"], None).is_err());
    }

    #[test]
    fn a_windows_download_stops_the_task_installs_then_starts_the_service_or_the_old_task() {
        let root = Dir::new();
        let bundle = root.join("bundle");
        let meta = executable("meta");
        put(bundle.join("lib/meta-harness/t3-0.1.11-win32-x64/t3"), "t3");
        put(bundle.join("bin").join(&meta), "meta");
        put(bundle.join("bin").join(executable("liq")), "liq");
        for notice in NOTICES {
            put(bundle.join(notice), notice);
        }
        put(bundle.join("bundle-info"), "1.0.0\nwin32-x64\n");
        let prefix = root.join("prefix");
        let attempt = |service: bool, homes: &[PathBuf], answer: bool| {
            let mut ran = Vec::new();
            let result = install_with(&bundle, &prefix, service, homes, |program, args, _| {
                let name = program.file_name().unwrap().to_string_lossy();
                ran.push(format!("{name} {}", args.join(" ")));
                Ok(answer || name == "schtasks")
            });
            (result, ran)
        };
        let end = "schtasks /End /TN Meta-Harness".to_owned();
        let start = "schtasks /Run /TN Meta-Harness".to_owned();
        let service = format!("{meta} service install");
        assert_eq!(
            attempt(true, &[], true),
            (Ok(()), vec![end.clone(), service.clone()])
        );
        assert_eq!(
            attempt(false, &[], true),
            (Ok(()), vec![end.clone(), start.clone()])
        );
        let (failed, ran) = attempt(true, &[], false);
        assert!(failed.unwrap_err().contains("did not start"));
        assert_eq!(ran, [end.clone(), service]);
        let inside = [prefix.join("lib/meta-harness/data")];
        std::fs::create_dir_all(&inside[0]).unwrap();
        let (refused, ran) = attempt(true, &inside, true);
        assert!(refused.is_err());
        assert_eq!(ran, [end, start]);
        put(bundle.join("bundle-info"), "1.0.0\n");
        assert!(install_files(&bundle, &prefix, "win32-x64", &[]).is_err());
        std::fs::remove_file(bundle.join("bundle-info")).unwrap();
        assert!(install_files(&bundle, &prefix, "win32-x64", &[]).is_err());
    }
}
