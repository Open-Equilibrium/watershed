use super::*;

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
        "lost delete",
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
        let plan = login::Plan::new(installation.launcher(), home.clone(), |name| {
            std::env::var(name).ok()
        })
        .unwrap();
        let (manager, register) =
            login::Manager::simulated_task(&root, (outcome != "fresh prefix").then_some(&plan));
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
            |launcher| manager.locked_task_at(launcher),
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
                            match step.args[0].as_str() {
                                "/Create" => register(Some(&plan)),
                                "/Delete" => {
                                    register(None);
                                    if outcome == "lost delete" {
                                        return Err("delete reply lost".into());
                                    }
                                }
                                _ => {}
                            }
                            if step.args[0] == "/Run" {
                                let launchers = ["meta", "liq"];
                                let launchers =
                                    launchers.map(|name| read(super::program(&prefix, name)));
                                started.push((current(), launchers));
                                if outcome == "lost start"
                                    || (outcome == "lost delete" && started.len() == 1)
                                {
                                    return Err("lost reply".to_owned());
                                }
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
            running_task(),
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
fn windows_never_stops_or_restarts_a_task_for_another_prefix() {
    for (service, changed) in [(true, false), (false, false), (true, true), (false, true)] {
        let root = Dir::new();
        let prefix = root.join("prefix");
        let other = root.join("other");
        let old = download(&root, "1.0.0", "win32-x64");
        let launcher = install_files(&old, &prefix, "win32-x64", &[]).unwrap();
        let foreign = install_files(&old, &other, "win32-x64", &[]).unwrap();
        let ended = std::cell::Cell::new(false);
        let plan = |program| login::Plan::new(program, root.join("home"), |_| None).unwrap();
        let own = login::Manager::existing_task(&prefix, &plan(launcher));
        let other_task = login::Manager::existing_task(&other, &plan(foreign.clone()));
        let result = install_with(
            &download(&root, "2.0.0", "win32-x64"),
            &prefix,
            "win32-x64",
            service,
            || Ok(vec![]),
            |path| {
                if changed && !ended.get() {
                    own.locked_task_at(path)
                } else {
                    other_task.locked_task_at(path)
                }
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
        install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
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
            running_task(),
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
            |_| Ok((None, registered.then(|| task(true)))),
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
            Ok(Some(task(true))),
        ] {
            let failed = install_with(
                &bundle,
                &prefix,
                "win32-x64",
                service,
                || Ok(vec![]),
                |_| query.clone().map(|task| (None, task)),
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
        install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
        std::fs::remove_file(installation.versions().join("state.json")).unwrap();
        let failed = install_with(
            &bundle,
            &prefix,
            "win32-x64",
            service,
            || Ok(vec![]),
            running_task(),
            |_, args, _| panic!("incomplete installation: {args:?}"),
        );
        assert!(failed.unwrap_err().contains("incomplete"));
        assert!(installation.state().unwrap().is_none());
    }
}

#[test]
fn windows_recovery_waits_for_another_prefix_to_finish_its_query() {
    let root = Dir::new();
    let prefix = root.join("first");
    let bundle = download(&root, "1.0.0", "win32-x64");
    let launcher = install_files(&bundle, &prefix, "win32-x64", &[]).unwrap();
    let home = root.join("data");
    let plan = login::Plan::new(launcher.clone(), home.clone(), |_| None).unwrap();
    let manager = login::Manager::existing_task(&root, &plan);
    let running = std::cell::Cell::new(true);
    let mut restarted = false;
    std::thread::scope(|scope| {
        let failed = install_with(
            &download(&root, "2.0.0", "win32-x64"),
            &prefix,
            "win32-x64",
            true,
            || Ok(vec![home.clone()]),
            |path| {
                let (lock, mut task) = manager.locked_task_at(path)?;
                task.as_mut().unwrap().active = running.get();
                Ok((lock, task))
            },
            |program, args, _| {
                match args[0] {
                    "/End" => running.set(false),
                    "service" => {
                        let other = Installation::at(root.join("second")).launcher();
                        let mut stopped = manager.locked_task_at(&launcher).unwrap().1.unwrap();
                        stopped.active = false;
                        let (pause, paused) = std::sync::mpsc::sync_channel(0);
                        let second = login::Manager::task_scheduler(&root, move || {
                            pause.send(()).unwrap();
                            pause.send(()).unwrap();
                            std::thread::sleep(Duration::from_millis(50));
                            Ok(Some(stopped.clone()))
                        });
                        scope.spawn(move || assert!(second.locked_task_at(&other).is_err()));
                        paused.recv().unwrap();
                        let result = install_service_at(
                            program,
                            Some(args[3]),
                            home.clone(),
                            &manager,
                            |_| unreachable!(),
                        );
                        paused.recv().unwrap();
                        return Err(std::io::Error::other(result.unwrap_err()));
                    }
                    "/Run" => restarted = true,
                    _ => unreachable!(),
                }
                Ok(true)
            },
        );
        assert!(failed.is_err() && restarted, "{failed:?}");
    });
}
