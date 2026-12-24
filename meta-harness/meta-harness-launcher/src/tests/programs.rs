use std::fs;

use super::fake::{Root, files};
use crate::installation::program_in;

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
    let theirs = ["1.1.0/notes", "2.0.0_1/notes", "notes", "1.0.0_9"];
    for file in theirs {
        root.put(&format!("prefix/versions/{file}"), "theirs");
    }
    let stay = root.installation().hold().unwrap().remove().unwrap();
    let names = ["1.0.0_9", "1.1.0", "2.0.0_1", "notes"];
    let versions = root.installation().versions();
    assert_eq!(stay, names.map(|name| versions.join(name)));
    assert_eq!(files(&root.path("prefix")), ["versions"]);
    for file in theirs {
        let kept = root.read(&format!("prefix/versions/{file}"));
        assert_eq!(kept.as_deref(), Some("theirs"));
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
