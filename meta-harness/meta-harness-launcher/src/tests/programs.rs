use std::fs;

use super::fake::{Root, files};
use crate::installation::{program_in, version_of};

fn beside(root: &Root, name: &str) -> Option<String> {
    fs::read_to_string(program_in(&root.path("prefix"), name)).ok()
}

#[test]
fn meta_and_liq_are_the_launcher_of_the_newest_download() {
    let root = Root::new();
    for version in ["1.0.0", "1.1.0", "1.1.0"] {
        root.install(version, "").unwrap();
        let launcher = Some(format!("launcher {version}"));
        assert_eq!(beside(&root, "meta"), launcher);
        assert_eq!(beside(&root, "liq"), launcher);
    }
}

#[test]
fn a_program_of_somebody_else_stays_and_nothing_is_changed() {
    for (name, installed, folder) in [
        ("meta", false, false),
        ("meta", true, false),
        ("meta", true, true),
        ("liq", false, false),
        ("liq", true, false),
        ("liq", false, true),
    ] {
        let root = Root::new();
        if installed {
            root.install("1.0.0", "").unwrap();
        }
        let place = program_in(&root.path("prefix"), name);
        let _ = fs::remove_file(&place);
        let theirs = if folder {
            place.join("notes")
        } else {
            place.clone()
        };
        fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        fs::write(&theirs, "theirs").unwrap();
        drop(root.held());
        let versions = root.installation().versions();
        let before = files(&versions);
        let refused = root.install("1.1.0", "").unwrap_err();
        assert!(refused.contains("nothing was changed"), "{refused}");
        assert_eq!(files(&versions), before);
        assert_eq!(root.held().check_removal(), Ok(()));
        assert_eq!(root.held().remove(), Ok(vec![place]));
        assert_eq!(files(&root.path("prefix")), ["bin"]);
        assert_eq!(fs::read(theirs).unwrap(), b"theirs");
    }
}

#[test]
fn uninstalling_leaves_what_no_installation_placed_and_names_it() {
    let root = Root::new();
    root.install("1.0.0", "").unwrap();
    root.install("1.1.0", "").unwrap();
    let theirs = [
        ".removing-1.0.0_1/notes",
        "1.1.0/notes",
        "2.0.0_1/notes",
        "notes",
        "1.0.0_9",
    ];
    for file in theirs {
        root.put(&format!("prefix/versions/{file}"), "theirs");
    }
    let stay = root.installation().hold().unwrap().remove().unwrap();
    let names = [".removing-1.0.0_1", "1.0.0_9", "1.1.0", "2.0.0_1", "notes"];
    let versions = root.installation().versions();
    assert_eq!(stay, names.map(|name| versions.join(name)));
    assert_eq!(files(&root.path("prefix")), ["versions"]);
    for file in theirs {
        let kept = root.read(&format!("prefix/versions/{file}"));
        assert_eq!(kept.as_deref(), Some("theirs"));
    }
}

#[test]
fn first_install_can_retry_after_every_interruption() {
    use super::disk::{self, Cut};
    for (staged, lose) in [(false, false), (true, false), (false, true), (true, true)] {
        for step in 0.. {
            let root = Root::new();
            for name in ["2.0.0_1", ".installing-2.0.0_1"] {
                root.put(&format!("prefix/versions/{name}/notes"), "theirs");
            }
            disk::cut_after(&root.0, Some(Cut::Steps(step)));
            let result = publish(&root, staged);
            if !disk::is_cut(&root.0) {
                result.unwrap();
                break;
            }
            disk::lose(&root.0, |limit| if lose { 0 } else { limit - 1 });
            for entry in files(&root.installation().versions()) {
                if entry.starts_with(".installing-") {
                    assert!(root.installation().program(&entry, "meta").is_err());
                }
            }
            publish(&root, staged)
                .unwrap_or_else(|error| panic!("staged {staged} step {step}: {error}"));
            assert!(root.installation().task_programs().is_ok());
            assert_eq!(root.held().remove().unwrap().len(), 2);
            for name in ["2.0.0_1", ".installing-2.0.0_1"] {
                assert_eq!(
                    root.read(&format!("prefix/versions/{name}/notes"))
                        .as_deref(),
                    Some("theirs")
                );
            }
        }
    }
}

#[test]
fn reinstall_recovers_when_uninstall_stops_after_removing_t3() {
    for staged in [false, true] {
        let root = Root::new();
        root.install("1.0.0", "").unwrap();
        super::disk::fail_once(
            &root.0,
            |step| matches!(step, crate::files::Step::RemoveFolder(path) if path.ends_with("lib")),
        );
        let error = root.held().remove().unwrap_err();
        assert!(error.contains("injected failure"), "{error}");
        publish(&root, staged).unwrap();
        assert_eq!(root.state().current, "2.0.0_1");
        assert_eq!(root.held().remove(), Ok(Vec::new()));
    }
}

#[test]
fn reinstall_after_uninstall_survives_each_loss_of_unflushed_changes() {
    for kept in 0.. {
        let root = Root::new();
        root.install("1.0.0", "").unwrap();
        super::disk::cut_after(&root.0, None);
        root.held().remove().unwrap();
        let mut complete = false;
        super::disk::lose(&root.0, |limit| {
            complete = kept == limit - 1;
            kept.min(limit - 1)
        });
        root.install("2.0.0", "").unwrap();
        assert_eq!(root.held().remove(), Ok(Vec::new()));
        if complete {
            break;
        }
    }
}

#[cfg(unix)]
#[test]
fn a_launcher_that_cannot_run_or_be_read_is_not_taken_as_it_is() {
    use std::os::unix::fs::PermissionsExt;
    let root = Root::new();
    let launcher = root.install("1.0.0", "").unwrap();
    let mode = |mode| {
        for name in ["meta", "liq"] {
            let program = program_in(&root.path("prefix"), name);
            fs::set_permissions(program, fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    mode(0o644);
    root.install("1.0.0", "").unwrap();
    for name in ["meta", "liq"] {
        let program = program_in(&root.path("prefix"), name);
        let mode = fs::metadata(program).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }
    mode(0o000);
    if fs::read(&launcher).is_err() {
        let unread = root.install("1.1.0", "").unwrap_err();
        assert!(unread.contains("Nothing was changed"), "{unread}");
        let held = root.installation().hold().unwrap();
        assert!(held.check_programs().is_err());
        assert_eq!(root.state().current, "1.0.0_2");
    }
}

#[cfg(windows)]
#[test]
fn a_program_in_use_is_replaced_as_soon_as_it_is_free() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = Root::new();
    let launcher = root.install("1.0.0", "").unwrap();
    let in_use = fs::File::options()
        .read(true)
        .share_mode(1)
        .open(launcher)
        .unwrap();
    std::thread::scope(|threads| {
        let installed = threads.spawn(|| root.install("1.1.0", ""));
        while beside(&root, "liq").as_deref() != Some("launcher 1.1.0") {
            assert!(!installed.is_finished());
            std::thread::yield_now();
        }
        assert_eq!(beside(&root, "meta").as_deref(), Some("launcher 1.0.0"));
        drop(in_use);
        installed.join().unwrap().unwrap();
    });
    assert_eq!(beside(&root, "meta").as_deref(), Some("launcher 1.1.0"));
}

#[test]
fn a_failed_selection_keeps_the_installed_launcher_even_after_a_trial_update() {
    let root = Root::new();
    root.install("1.0.0", "").unwrap();
    let mut before = root.state();
    before.previous = Some(before.current);
    before.current = root.place("1.1.0", "");
    root.held().record(&before).unwrap();
    root.put("prefix/versions/launcher.new", "interrupted");
    fs::create_dir(root.path("prefix/versions/state.next")).unwrap();
    assert!(
        root.install("2.0.0", "")
            .unwrap_err()
            .contains("state.json")
    );
    assert_eq!(root.state(), before);
    for name in ["meta", "liq"] {
        assert_eq!(beside(&root, name).as_deref(), Some("launcher 1.0.0"));
    }
    assert_eq!(
        root.read("prefix/versions/launcher").as_deref(),
        Some("launcher 1.0.0")
    );
    assert!(!root.path("prefix/versions/launcher.new").exists());
    assert!(!root.path("prefix/versions/2.0.0_1").exists());
}

#[test]
fn failed_launcher_restoration_blocks_restart_and_keeps_both_ownership_records() {
    let root = Root::new();
    root.install("1.0.0", "").unwrap();
    let installation = root.installation();
    let versions = installation.versions();
    fs::create_dir(versions.join("state.next")).unwrap();
    super::disk::cannot_copy(&root.0, versions.join("launcher"));
    let error = root.install("2.0.0", "").unwrap_err();
    assert!(error.contains("restore the launchers"), "{error}");
    assert!(installation.task_programs().is_err());
    assert_eq!(root.state().current, "1.0.0_1");
    assert_eq!(
        root.read("prefix/versions/launcher").unwrap(),
        "launcher 1.0.0"
    );
    assert_eq!(
        root.read("prefix/versions/launcher.new").unwrap(),
        "launcher 2.0.0"
    );
    fs::remove_dir(versions.join("state.next")).unwrap();
    root.install("3.0.0", "").unwrap();
    assert_eq!(beside(&root, "meta").unwrap(), "launcher 3.0.0");
    assert!(installation.task_programs().is_ok());
}

fn publish(root: &Root, staged: bool) -> Result<(), String> {
    let installation = root.installation();
    let bundle = root.download("2.0.0");
    let prepared = installation.prepare_install(&bundle, || Ok(()))?;
    if !staged {
        return prepared.install().map(drop);
    }
    let before = installation.state()?.unwrap_or_default();
    let (path, _lock) = prepared.stage()?;
    drop(prepared);
    let held = installation.hold()?;
    let staged = held.staged_install(&path, &before.current)?;
    staged.activate()?;
    staged.keep();
    Ok(())
}

#[test]
fn a_replacement_is_taken_back_only_while_it_cannot_have_begun() {
    for begun in [false, true] {
        let root = Root::new();
        root.install("1.0.0", "").unwrap();
        let installation = root.installation();
        let bundle = root.download("2.0.0");
        let prepared = installation.prepare_install(&bundle, || Ok(())).unwrap();
        let (path, lock) = prepared.stage().unwrap();
        drop(prepared);
        let held = installation.hold().unwrap();
        let staged = held.staged_install(&path, "1.0.0_1").unwrap();
        staged.activate().unwrap();
        let _lock = (!begun).then_some(lock);
        assert_eq!(staged.take_back().is_err(), begun);
        let version = if begun { "2.0.0" } else { "1.0.0" };
        assert_eq!(root.state().current, format!("{version}_1"));
        assert_eq!(beside(&root, "meta"), Some(format!("launcher {version}")));
    }
}

fn check_recovery(root: &Root, staged: bool) -> bool {
    let installation = root.installation();
    let before = installation.state().unwrap();
    let programs = installation.task_programs().ok();
    let Err(error) = publish(root, staged) else {
        return false;
    };
    assert!(error.contains("injected failure"), "{error}");
    let recovered = installation.state().unwrap();
    assert_eq!(recovered, before, "{error}");
    assert!(
        !installation.versions().join("launcher.new").exists(),
        "{error}"
    );
    assert!(installation.task_programs().ok() == programs, "{error}");
    if let Some(state) = recovered {
        let program = installation.program(&state.current, "meta").unwrap();
        assert_eq!(fs::read_to_string(program).unwrap(), "meta 1.0.0");
        installation
            .program(state.previous.as_ref().unwrap(), "meta")
            .unwrap();
        for name in ["meta", "liq"] {
            assert_eq!(beside(root, name).unwrap(), "launcher 1.0.0");
        }
        assert_eq!(
            root.read("prefix/versions/launcher").unwrap(),
            "launcher 1.0.0"
        );
    } else {
        assert!(!installation.versions().join("launcher").exists());
        assert_eq!([beside(root, "meta"), beside(root, "liq")], [None, None]);
    }
    if !staged {
        assert!(!root.path("prefix/versions/2.0.0_1").exists(), "{error}");
    }
    super::disk::lose(&root.0, |_| 0);
    if before.is_none() {
        publish(root, staged).unwrap();
        return true;
    }
    assert_eq!(installation.state().unwrap(), before, "{error}");
    let bundle = root.download("2.0.0");
    let mut retry = installation.prepare_install(&bundle, || Ok(())).unwrap();
    assert!(retry.task_programs().ok() == programs, "{error}");
    true
}

#[test]
fn direct_install_recovers_after_a_partial_launcher_copy() {
    partial_launcher_copy(false);
}

#[test]
fn staged_install_recovers_after_a_partial_launcher_copy() {
    partial_launcher_copy(true);
}

fn partial_launcher_copy(staged: bool) {
    for mut remaining in [1, 2] {
        let root = Root::new();
        root.install("0.9.0", "").unwrap();
        root.install("1.0.0", "").unwrap();
        super::disk::fail_once(&root.0, move |step| {
            if let crate::files::Step::Copy { from, to } = step
                && from.ends_with("launcher.new")
            {
                remaining -= 1;
                if remaining == 0 {
                    fs::write(to, &fs::read(from).unwrap()[..5]).unwrap();
                    return true;
                }
            }
            false
        });
        assert!(check_recovery(&root, staged));
        publish(&root, staged).unwrap();
        assert_eq!(version_of(&root.state().current), "2.0.0");
        assert!(
            !root.path("prefix/versions/2.0.0_1").exists() || root.state().current == "2.0.0_1"
        );
        assert!(!root.path("prefix/versions/.program").exists());
        assert!(!root.path("prefix/versions/launcher.next").exists());
        assert!(root.installation().task_programs().is_ok());
    }
}

#[test]
fn direct_install_recovers_after_ownership_rename_fails() {
    failed_ownership_rename(false);
}

#[test]
fn staged_install_recovers_after_ownership_rename_fails() {
    failed_ownership_rename(true);
}

fn failed_ownership_rename(staged: bool) {
    let root = Root::new();
    root.install("0.9.0", "").unwrap();
    root.install("1.0.0", "").unwrap();
    super::disk::fail_once(
        &root.0,
        |step| matches!(step, crate::files::Step::Rename { to, .. } if to.ends_with("launcher")),
    );
    assert!(check_recovery(&root, staged));
}

#[test]
fn every_failed_publication_step_leaves_the_previous_task_runnable() {
    for staged in [false, true] {
        for installed in [true, false] {
            for index in 0.. {
                let root = Root::new();
                if installed {
                    root.install("0.9.0", "").unwrap();
                    root.install("1.0.0", "").unwrap();
                }
                let mut publishing = false;
                let mut remaining = index;
                super::disk::fail_once(&root.0, move |step| {
                    use crate::files::Step;
                    publishing |=
                        matches!(step, Step::Write { file, .. } if file.ends_with("launcher.next"));
                    if !publishing {
                        return false;
                    }
                    if remaining == 0 {
                        return true;
                    }
                    remaining -= 1;
                    false
                });
                if !check_recovery(&root, staged) {
                    assert!(index > 0);
                    break;
                }
            }
        }
    }
}

#[test]
fn neither_publication_nor_recovery_overwrites_a_concurrent_change() {
    use crate::files::Step;
    for fail in [true, false] {
        for file in ["launcher", "launcher.new", "state.json", "meta", "liq"] {
            let root = Root::new();
            root.install("1.0.0", "").unwrap();
            let installation = root.installation();
            let changed = match file {
                "meta" | "liq" => installation.beside_launcher(file),
                _ => installation.versions().join(file),
            };
            let replace = changed.clone();
            let mut first = true;
            super::disk::fail_once(&root.0, move |step| {
                let change = if fail {
                    matches!(step, Step::Rename { to, .. } if to.ends_with("state.json"))
                } else {
                    matches!(step, Step::Flush(path) if path.ends_with("prefix/bin"))
                };
                if change && first {
                    first = false;
                    fs::write(&replace, "other").unwrap();
                    return fail;
                }
                false
            });
            assert!(publish(&root, !fail).is_err(), "{file}");
            assert_eq!(fs::read(changed).unwrap(), b"other", "{file}");
            for name in ["meta", "liq"] {
                if name != file {
                    assert_ne!(beside(&root, name).unwrap(), "other", "{file}");
                }
            }
            assert!(installation.task_programs().is_err());
        }
    }
}

#[test]
fn fresh_rollback_preserves_meta_replaced_while_removing_liq() {
    for staged in [true, false] {
        let root = Root::new();
        let installation = root.installation();
        fs::create_dir_all(installation.versions().join("state.next")).unwrap();
        let liq = installation.beside_launcher("liq");
        let meta = installation.launcher();
        super::disk::fail_once(&root.0, move |step| {
            if matches!(step, crate::files::Step::RemoveFile(path) if *path == liq) {
                fs::write(&meta, "other").unwrap();
            }
            false
        });
        let error = publish(&root, staged).unwrap_err();
        assert_eq!(beside(&root, "meta").as_deref(), Some("other"), "{error}");
        assert!(error.contains("restore the launchers"), "{error}");
        assert!(installation.task_programs().is_err());
    }
}

#[test]
fn publication_preserves_edits_during_record_sync() {
    use crate::files::Step;
    for staged in [true, false] {
        for (next, name, edit) in [
            ("state.next", "state.json", r#"{"current":"other"}"#),
            (
                "state.next",
                "state.json",
                r#"{"current":"1.0.0_1","extra":1}"#,
            ),
            ("launcher.next", "launcher.new", "other"),
            ("state.next", "state.next", "other"),
            ("launcher.next", "launcher.next", "other"),
        ] {
            let root = Root::new();
            root.install("1.0.0", "").unwrap();
            let changed = root.installation().versions().join(name);
            let replace = changed.clone();
            super::disk::fail_once(&root.0, move |step| {
                if matches!(step, Step::Commit(path) if path.ends_with(next)) {
                    fs::write(&replace, edit).unwrap();
                }
                false
            });
            assert!(publish(&root, staged).is_err(), "{name}");
            assert_eq!(fs::read_to_string(changed).unwrap(), edit, "{name}");
        }
    }
}

#[test]
fn rollback_preserves_pending_ownership_changed_during_the_last_bin_flush() {
    for staged in [true, false] {
        let root = Root::new();
        root.install("1.0.0", "").unwrap();
        let installation = root.installation();
        let versions = installation.versions();
        fs::create_dir(versions.join("state.next")).unwrap();
        let meta = installation.launcher();
        super::disk::fail_once(&root.0, move |step| {
            if matches!(step, crate::files::Step::Flush(path) if path.ends_with("prefix/bin"))
                && fs::read(&meta).unwrap() == b"launcher 1.0.0"
                && fs::read(installation.beside_launcher("liq")).unwrap() == b"launcher 1.0.0"
            {
                fs::write(versions.join("launcher.new"), "other").unwrap();
            }
            false
        });
        let error = publish(&root, staged).unwrap_err();
        assert_eq!(
            root.read("prefix/versions/launcher.new").as_deref(),
            Some("other"),
            "{error}"
        );
        assert!(error.contains("restore the launchers"), "{error}");
        assert!(root.installation().task_programs().is_err());
    }
}

#[test]
fn activation_rechecks_the_records_validated_before_preparation() {
    for staged in [false, true] {
        for name in ["launcher", "launcher.new", "state.json"] {
            let root = Root::new();
            root.install("1.0.0", "").unwrap();
            let installation = root.installation();
            let bundle = root.download("2.0.0");
            let prepared = installation.prepare_install(&bundle, || Ok(())).unwrap();
            let file = installation.versions().join(name);
            let edit = r#"{"current":"1.0.0_1","extra":1}"#;
            let result = if staged {
                let (program, _lock) = prepared.stage().unwrap();
                drop(prepared);
                let held = installation.hold().unwrap();
                let staged = held.staged_install(&program, "1.0.0_1").unwrap();
                fs::write(&file, edit).unwrap();
                staged.activate()
            } else {
                fs::write(&file, edit).unwrap();
                prepared.install().map(drop)
            };
            assert!(result.is_err(), "{name}");
            assert_eq!(fs::read_to_string(file).unwrap(), edit);
            assert_eq!(beside(&root, "meta").unwrap(), "launcher 1.0.0");
        }
    }
}

#[test]
fn a_change_during_the_ownership_commit_cannot_report_success() {
    use crate::files::Step;
    for staged in [false, true] {
        let root = Root::new();
        root.install("1.0.0", "").unwrap();
        let versions = root.installation().versions();
        let mut renamed = false;
        super::disk::fail_once(&root.0, move |step| {
            renamed |= matches!(step, Step::Rename { to, .. } if to.ends_with("launcher"));
            if renamed && matches!(step, Step::Commit(path) if *path == versions) {
                fs::write(versions.join("launcher"), "other").unwrap();
            }
            false
        });
        assert!(publish(&root, staged).is_err());
        assert_eq!(root.read("prefix/versions/launcher").unwrap(), "other");
        assert!(root.installation().task_programs().is_err());
    }
}

#[test]
fn rollback_does_not_reuse_a_replaced_temporary_executable() {
    use crate::files::Step;
    for staged in [false, true] {
        let root = Root::new();
        root.install("1.0.0", "").unwrap();
        let mut copies = 0;
        super::disk::fail_once(&root.0, move |step| {
            if let Step::Flush(path) = step
                && path.ends_with(".program")
            {
                copies += 1;
                if copies == 2 {
                    fs::write(path, "other").unwrap();
                }
            }
            false
        });
        assert!(publish(&root, staged).is_err());
        assert_eq!(
            root.read("prefix/versions/.program").as_deref(),
            Some("other")
        );
    }
}

#[test]
fn rollback_leaves_both_occupied_staging_paths_alone_and_blocks_restart() {
    for staged in [false, true] {
        let root = Root::new();
        root.install("1.0.0", "").unwrap();
        let installation = root.installation();
        let versions = installation.versions();
        super::disk::fail_once(&root.0, move |step| {
            if matches!(step, crate::files::Step::Flush(path) if path.ends_with("prefix/bin")) {
                fs::write(versions.join(".program"), "other").unwrap();
                fs::write(versions.join("launcher.next"), "theirs").unwrap();
                return true;
            }
            false
        });
        let error = publish(&root, staged).unwrap_err();
        assert!(error.contains("restore the launchers"), "{error}");
        assert_eq!(root.read("prefix/versions/.program").unwrap(), "other");
        assert_eq!(
            root.read("prefix/versions/launcher.next").unwrap(),
            "theirs"
        );
        assert!(installation.task_programs().is_err());
    }
}

#[test]
fn publication_keeps_files_that_appear_in_vacated_staging_paths() {
    use crate::files::Step;
    for staged in [false, true] {
        for name in [".program", "state.next"] {
            let root = Root::new();
            root.install("1.0.0", "").unwrap();
            let path = root.installation().versions().join(name);
            let changed = path.clone();
            super::disk::fail_once(&root.0, move |step| {
                if matches!(step, Step::Flush(path) if path.ends_with("prefix/bin"))
                    && !changed.exists()
                {
                    fs::write(&changed, "other").unwrap();
                }
                false
            });
            assert!(publish(&root, staged).is_err(), "{name}");
            assert_eq!(fs::read(path).unwrap(), b"other");
        }
    }
}

#[test]
fn an_executable_changed_during_selection_sync_blocks_selection() {
    use crate::files::Step;
    for staged in [false, true] {
        let root = Root::new();
        root.install("1.0.0", "").unwrap();
        let meta = root.installation().launcher();
        super::disk::fail_once(&root.0, move |step| {
            if matches!(step, Step::Commit(path) if path.ends_with("state.next")) {
                fs::write(&meta, "other").unwrap();
            }
            false
        });
        assert!(publish(&root, staged).is_err());
        assert_eq!(beside(&root, "meta").unwrap(), "other");
        assert_eq!(root.state().current, "1.0.0_1");
    }
}
