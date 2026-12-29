use super::*;

#[test]
fn windows_restarts_the_previous_executable_after_an_installer_refusal() {
    for incoming in ["1.0.0", "2.0.0"] {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let installation = Installation::at(&prefix);
        for version in ["0.9.0", "1.0.0"] {
            let bundle = download(&root, version, "win32-x64");
            install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
        }
        let before = installation.state().unwrap().unwrap();
        let old = installation.program(&before.current, "meta").unwrap();
        let bundle = download(&root, incoming, "win32-x64");
        let mut restarted = false;
        let error = install_with(
            &bundle,
            &prefix,
            "win32-x64",
            true,
            || Ok(vec![]),
            || Ok(Some(Installation::at(&prefix).launcher())),
            |program, args, _| match args[0] {
                "/End" => Ok(true),
                "service" => {
                    assert_ne!(program, old);
                    Err(std::io::Error::other("installer unavailable"))
                }
                "/Run" => {
                    assert!(installation.hold().is_err());
                    let state = installation.state().unwrap().unwrap();
                    assert_eq!(installation.program(&state.current, "meta").unwrap(), old);
                    assert_eq!(state, before);
                    installation
                        .program(state.previous.as_ref().unwrap(), "meta")
                        .unwrap();
                    assert_eq!(read(installation.launcher()), "meta-launcher 1.0.0");
                    restarted = true;
                    Ok(true)
                }
                _ => unreachable!(),
            },
        )
        .unwrap_err();
        assert!(
            restarted && error.contains("installer unavailable"),
            "{error}"
        );
    }
}

#[test]
fn a_previous_version_cannot_select_itself_as_a_staged_installer() {
    let root = Dir::new();
    let prefix = root.join("prefix");
    for version in ["1.0.0", "2.0.0"] {
        let bundle = download(&root, version, "win32-x64");
        install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
    }
    let installation = Installation::at(&prefix);
    let before = installation.state().unwrap().unwrap();
    let old = installation.program("1.0.0_1", "meta").unwrap();
    let manager = login::Manager::task_scheduler(&root, || Ok(None));
    let refused = install_service_at(
        &old,
        Some(&before.current),
        root.join("home"),
        &manager,
        |_| panic!("an old version cannot change the task"),
    );
    assert!(refused.is_err() && !manager.file.exists());
    assert!(!root.join("home").exists());
    assert_eq!(installation.state().unwrap().unwrap(), before);
}

#[test]
fn windows_publishes_the_staged_version_only_when_ready_to_change_the_task() {
    for outcome in [
        "success",
        "fresh prefix",
        "lost start",
        "concurrent install",
        "missing program",
    ] {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let installation = Installation::at(&prefix);
        let old = download(&root, "1.0.0", "win32-x64");
        if outcome != "fresh prefix" {
            install_files(&old, &prefix, "win32-x64", &[]).unwrap();
        }
        let home = root.join("home");
        let manager = if outcome == "fresh prefix" {
            login::Manager::task_scheduler(&root, || Ok(None))
        } else {
            let plan = login::Plan::new(installation.launcher(), home.clone(), |_| None).unwrap();
            login::Manager::existing_task(&root, &plan)
        };
        let saved = std::fs::read(&manager.file).ok();
        let current = || installation.state().unwrap().unwrap_or_default().current;
        let bundle = download(&root, "2.0.0", "win32-x64");
        let (mut steps, mut started) = (Vec::new(), Vec::new());
        let result = install_with(
            &bundle,
            &prefix,
            "win32-x64",
            true,
            || Ok(vec![home.clone()]),
            || manager.task_launcher(),
            |program, args, _| match args[0] {
                "/End" if outcome != "fresh prefix" => Ok(true),
                "service" => {
                    let selected;
                    let program = if outcome == "fresh prefix" {
                        assert_eq!(current(), "2.0.0_1");
                        assert_eq!(args, ["service", "install"]);
                        assert_eq!(program, installation.launcher());
                        selected = installation.program(&current(), "meta").unwrap();
                        selected.as_path()
                    } else {
                        assert_eq!(current(), "1.0.0_1");
                        assert_eq!(args, ["service", "install", "--from", "1.0.0_1"]);
                        program
                    };
                    if outcome == "concurrent install" {
                        install_files(&old, &prefix, "win32-x64", &[]).unwrap();
                    } else if outcome == "missing program" {
                        std::fs::remove_file(installation.program(&current(), "meta").unwrap())
                            .unwrap();
                        return Err(std::io::Error::other("installer unavailable"));
                    }
                    let installed = install_service_at(
                        program,
                        args.get(3).copied(),
                        home.clone(),
                        &manager,
                        |step| {
                            assert!(installation.hold().is_err());
                            if steps.len() < 3 {
                                assert_eq!(
                                    installation.program(&current(), "meta").unwrap(),
                                    program
                                );
                            }
                            steps.push(step.args[0].clone());
                            if step.args[0] == "/Run" {
                                let launchers = ["meta", "liq"];
                                let launchers =
                                    launchers.map(|name| read(super::program(&prefix, name)));
                                started.push((current(), launchers));
                            }
                            if outcome == "lost start" && step.args[0] == "/Run" {
                                return Err("lost reply".to_owned());
                            }
                            Ok(())
                        },
                    );
                    if steps.is_empty() {
                        return Err(std::io::Error::other(installed.unwrap_err()));
                    }
                    Ok(installed.is_ok())
                }
                _ => panic!("the parent must not start a changed or unverified task"),
            },
        );
        assert_eq!(
            result.is_ok(),
            matches!(outcome, "success" | "fresh prefix"),
            "{result:?}"
        );
        match outcome {
            "concurrent install" | "missing program" => {
                let expected = if outcome == "concurrent install" {
                    "1.0.0_2"
                } else {
                    "1.0.0_1"
                };
                assert_eq!(current(), expected);
                assert!(steps.is_empty());
                assert_eq!(std::fs::read(&manager.file).ok(), saved);
                assert!(result.unwrap_err().contains("previous task"));
            }
            "fresh prefix" => {
                assert_eq!(current(), "2.0.0_1");
                assert_eq!(steps, ["/Create", "/Run"]);
            }
            "success" => {
                assert_eq!(current(), "2.0.0_1");
                assert_eq!(steps, ["/End", "/Create", "/Run"]);
            }
            _ => {
                assert_eq!(current(), "1.0.0_1");
                assert_eq!(steps[..3], ["/End", "/Create", "/Run"]);
                assert_eq!(steps[3..], ["/End", "/Delete", "/Create", "/Run"]);
                let launched = |version: &str| {
                    let launcher = format!("meta-launcher {version}");
                    (format!("{version}_1"), [launcher.clone(), launcher])
                };
                assert_eq!(started, [launched("2.0.0"), launched("1.0.0")]);
                assert!(!prefix.join("versions/2.0.0_1").exists());
                assert_eq!(std::fs::read(&manager.file).ok(), saved);
                assert!(result.unwrap_err().contains("installed version stays"));
            }
        }
    }
}

#[test]
fn windows_restores_both_launchers_before_restarting_after_selection_write_failure() {
    for service in [true, false] {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let installation = Installation::at(&prefix);
        for version in ["0.9.0", "1.0.0", "1.0.0"] {
            let bundle = download(&root, version, "win32-x64");
            install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
        }
        let before = installation.state().unwrap().unwrap();
        let manager = login::Manager::task_scheduler(&root, || Ok(None));
        let bundle = download(&root, "2.0.0", "win32-x64");
        std::fs::create_dir(prefix.join("versions/state.next")).unwrap();
        let mut restarted = false;
        let error = install_with(
            &bundle,
            &prefix,
            "win32-x64",
            service,
            || Ok(vec![]),
            || Ok(Some(Installation::at(&prefix).launcher())),
            |path, args, _| match args[0] {
                "/End" => Ok(true),
                "service" => {
                    let failure = install_service_at(
                        path,
                        Some(args[3]),
                        root.join("home"),
                        &manager,
                        |_| panic!("selection failed"),
                    )
                    .unwrap_err();
                    Err(std::io::Error::other(failure))
                }
                "/Run" => {
                    assert!(installation.hold().is_err());
                    assert_eq!(installation.state().unwrap().unwrap(), before);
                    for name in ["meta", "liq"] {
                        assert_eq!(read(program(&prefix, name)), "meta-launcher 1.0.0");
                    }
                    assert_eq!(
                        read(prefix.join("versions/launcher")),
                        "meta-launcher 1.0.0"
                    );
                    assert_eq!(
                        read(installation.program(&before.current, "meta").unwrap()),
                        "meta 1.0.0"
                    );
                    for kept in ["0.9.0_1", "1.0.0_1"] {
                        installation.program(kept, "meta").unwrap();
                    }
                    restarted = true;
                    Ok(true)
                }
                _ => unreachable!(),
            },
        )
        .unwrap_err();
        assert!(restarted && error.contains("state.json"), "{error}");
        assert!(!manager.file.exists());
    }
}

#[test]
fn windows_does_not_restart_after_a_program_or_its_ownership_record_changes() {
    for changed in ["launcher", "selected", "record", "pending"] {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let installation = Installation::at(&prefix);
        let bundle = download(&root, "1.0.0", "win32-x64");
        install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
        let replaced = match changed {
            "launcher" => installation.launcher(),
            "selected" => installation.program("1.0.0_1", "meta").unwrap(),
            "record" => installation.versions().join("launcher"),
            _ => installation.versions().join("launcher.new"),
        };
        let error = install_with(
            &download(&root, "2.0.0", "win32-x64"),
            &prefix,
            "win32-x64",
            true,
            || Ok(vec![]),
            || Ok(Some(Installation::at(&prefix).launcher())),
            |_, args, _| match args[0] {
                "/End" => Ok(true),
                "service" => {
                    put_program(&replaced, "unrelated");
                    Err(std::io::Error::other("installer unavailable"))
                }
                _ => panic!("a replaced program cannot be restarted"),
            },
        )
        .unwrap_err();
        assert!(error.contains("previous task"), "{error}");
        assert_eq!(read(replaced), "unrelated");
    }
}

#[test]
fn windows_never_stops_or_restarts_a_task_for_another_prefix() {
    for (service, changed) in [(true, false), (false, false), (true, true), (false, true)] {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let other = root.join("other");
        let old = download(&root, "1.0.0", "win32-x64");
        let launcher = install_files(&old, &prefix, "win32-x64", &[]).unwrap();
        let foreign = install_files(&old, &other, "win32-x64", &[]).unwrap();
        let ended = std::cell::Cell::new(false);
        let result = install_with(
            &download(&root, "2.0.0", "win32-x64"),
            &prefix,
            "win32-x64",
            service,
            || Ok(vec![]),
            || {
                Ok(Some(if changed && !ended.get() {
                    launcher.clone()
                } else {
                    foreign.clone()
                }))
            },
            |_, args, _| match args[0] {
                "/End" if changed => {
                    ended.set(true);
                    Ok(true)
                }
                "service" if changed => Err(std::io::Error::other("installer unavailable")),
                _ => panic!("a different task must stay untouched: {args:?}"),
            },
        );
        assert_eq!(ended.get(), changed);
        assert!(result.unwrap_err().contains("another installation"));
        assert_eq!(read(&foreign), "meta-launcher 1.0.0");
    }
}

#[test]
fn windows_recovers_a_publication_that_was_cut_before_the_selection() {
    for (service, replaced) in [(true, 0), (false, 0), (true, 1), (false, 2)] {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let installation = Installation::at(&prefix);
        let bundle = download(&root, "1.0.0", "win32-x64");
        let launcher = install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
        put_program(prefix.join("versions/launcher.new"), "meta-launcher 2.0.0");
        for name in &["liq", "meta"][..replaced] {
            put_program(program(&prefix, name), "meta-launcher 2.0.0");
        }
        let mut ran = Vec::new();
        install_with(
            &download(&root, "2.0.0", "win32-x64"),
            &prefix,
            "win32-x64",
            service,
            || Ok(vec![]),
            || Ok(Some(launcher.clone())),
            |_, args, _| {
                ran.push(args[0].to_owned());
                Ok(true)
            },
        )
        .unwrap();
        assert_eq!(ran, ["/End", if service { "service" } else { "/Run" }]);
        assert!(!prefix.join("versions/launcher.new").exists());
        let current = installation.state().unwrap().unwrap().current;
        assert_eq!(current, if service { "1.0.0_1" } else { "2.0.0_1" });
    }
}

#[test]
fn windows_reinstalls_after_an_interrupted_uninstall_or_first_publication() {
    for (service, publishing, registered) in (0..8).map(|i| (i & 1 > 0, i & 2 > 0, i & 4 > 0)) {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let installation = Installation::at(&prefix);
        let versions = installation.versions();
        let bundle = download(&root, "1.0.0", "win32-x64");
        let launcher = install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
        let pending = versions.join("launcher.new");
        std::fs::remove_file(versions.join("state.json")).unwrap();
        let liq = installation.beside_launcher("liq");
        if publishing {
            std::fs::rename(versions.join("launcher"), &pending).unwrap();
            std::fs::remove_file(&launcher).unwrap();
        } else {
            std::fs::remove_file(&liq).unwrap();
        }
        let mut started = false;
        let result = install_with(
            &download(&root, "2.0.0", "win32-x64"),
            &prefix,
            "win32-x64",
            service,
            || Ok(vec![]),
            || Ok(registered.then(|| launcher.clone())),
            |program, args, _| {
                assert!(!registered);
                assert_eq!(program, launcher);
                assert_eq!(args, ["service", "install"]);
                started = true;
                Ok(true)
            },
        );
        if registered {
            assert!(result.unwrap_err().contains("incomplete"));
            assert!(installation.state().unwrap().is_none());
            assert_eq!(pending.exists(), publishing);
            assert_eq!(launcher.exists(), !publishing);
            assert_eq!(liq.exists(), publishing);
            assert_eq!(
                read(if publishing { pending } else { launcher }),
                "meta-launcher 1.0.0"
            );
        } else {
            result.unwrap();
            assert_eq!(started, service);
            assert!(!pending.exists());
            assert_eq!(installation.state().unwrap().unwrap().current, "2.0.0_1");
            for path in [launcher, liq, versions.join("launcher")] {
                assert_eq!(read(path), "meta-launcher 2.0.0");
            }
        }
    }
}

#[test]
fn windows_requires_a_successful_task_query_even_without_a_previous_selection() {
    for service in [false, true] {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let installation = Installation::at(&prefix);
        let bundle = download(&root, "1.0.0", "win32-x64");
        for query in [
            Err("scheduler unavailable".to_owned()),
            Ok(Some(installation.launcher())),
        ] {
            let failed = install_with(
                &bundle,
                &prefix,
                "win32-x64",
                service,
                || Ok(vec![]),
                || query.clone(),
                |_, args, _| panic!("unverified task: {args:?}"),
            );
            let reason = if query.is_ok() {
                "incomplete"
            } else {
                "scheduler"
            };
            assert!(failed.unwrap_err().contains(reason));
            assert!(installation.state().unwrap().is_none());
            assert!(!installation.launcher().exists());
        }
    }
}
