#[cfg(unix)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::fake::{Root, files};
use crate::files::plain;
use crate::{Installation, bundle_info};

#[test]
fn an_install_keeps_the_version_before_and_the_folder_it_replaces() {
    let root = Root::new();
    for (version, current, previous, folders) in [
        ("1.0.0", "1.0.0_1", None, vec!["1.0.0_1"]),
        (
            "1.1.0",
            "1.1.0_1",
            Some("1.0.0_1"),
            vec!["1.0.0_1", "1.1.0_1"],
        ),
        (
            "1.2.0",
            "1.2.0_1",
            Some("1.1.0_1"),
            vec!["1.1.0_1", "1.2.0_1"],
        ),
        (
            "1.2.0",
            "1.2.0_2",
            Some("1.1.0_1"),
            vec!["1.1.0_1", "1.2.0_1", "1.2.0_2"],
        ),
        (
            "1.2.0",
            "1.2.0_3",
            Some("1.1.0_1"),
            vec!["1.1.0_1", "1.2.0_2", "1.2.0_3"],
        ),
    ] {
        let launcher = root.install(version, "").unwrap();
        assert_eq!(launcher, root.installation().launcher());
        let state = root.state();
        let selected = (state.current.as_str(), state.previous.as_deref());
        assert_eq!(selected, (current, previous));
        let mut kept = files(&root.installation().versions());
        kept.retain(|name| name.contains('_'));
        assert_eq!(kept, folders);
    }
}

#[test]
fn only_a_whole_download_with_a_plain_version_is_installed() {
    let root = Root::new();
    let bundle = root.download("1.0.0");
    let held = root.installation().hold().unwrap();
    for wrong in ["", ".", "..", "../1.0.0", "1.0.0/", "/1.0.0", ".1", "1_1"] {
        root.put("downloads/1.0.0/bundle-info", &format!("{wrong}\nany\n"));
        assert!(held.install(&bundle).is_err(), "{wrong:?}");
    }
    root.put("downloads/1.0.0/bundle-info", "1.0.0\nany\n");
    assert_eq!(
        bundle_info(&bundle),
        Ok(("1.0.0".to_owned(), "any".to_owned()))
    );
    #[cfg(unix)]
    {
        let info = bundle.join("bundle-info");
        std::os::unix::fs::symlink(&info, bundle.join("link")).unwrap();
        let refused = held.install(&bundle).unwrap_err();
        assert!(refused.contains("neither a file nor a folder"), "{refused}");
        fs::remove_file(bundle.join("link")).unwrap();
        fs::rename(&info, root.path("info")).unwrap();
        std::os::unix::fs::symlink(root.path("info"), &info).unwrap();
        let refused = held.install(&bundle).unwrap_err();
        assert!(refused.contains("neither a file nor a folder"), "{refused}");
    }
    assert_eq!(files(&root.installation().versions()), [".lock"]);
    assert_eq!(root.installation().state(), Ok(None));
    root.put("prefix/versions/state.json", "{");
    let damaged = root.installation().state().unwrap_err();
    assert!(damaged.contains("damaged"), "{damaged}");
}

#[test]
fn a_version_that_runs_is_not_removed_by_later_installations() {
    let root = Root::new();
    let there = || root.installation().versions().join("1.0.0_1").exists();
    root.install("1.0.0", "").unwrap();
    let running = root.installation().running("1.0.0_1").unwrap();
    assert_eq!(root.held().runs(Duration::ZERO), Ok(true));
    for version in ["1.1.0", "1.2.0", "1.0.0", "1.0.0"] {
        root.install(version, "").unwrap();
        assert!(there(), "{version}");
    }
    drop(running);
    assert_eq!(root.held().runs(Duration::ZERO), Ok(false));
    root.install("1.3.0", "").unwrap();
    assert!(!there());
}

#[cfg(unix)]
#[test]
fn only_a_version_that_can_run_is_selected() {
    use std::os::unix::fs::PermissionsExt;
    let root = Root::new();
    root.install("1.0.0", "").unwrap();
    let bundle = root.download("1.1.0");
    for name in ["meta", "liq", "meta-launcher"] {
        let program = bundle.join("bin").join(name);
        fs::set_permissions(&program, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(root.held().install(&bundle).is_err(), "{name}");
        fs::remove_file(&program).unwrap();
        assert!(root.held().install(&bundle).is_err(), "{name}");
        assert_eq!(root.state().current, "1.0.0_1");
        assert!(!root.installation().versions().join("1.1.0_1").exists());
        root.download("1.1.0");
    }
    for file in ["bundle-info", "bin/meta"] {
        fs::set_permissions(bundle.join(file), fs::Permissions::from_mode(0o555)).unwrap();
    }
    root.held().install(&bundle).unwrap();
    assert_eq!(root.state().current, "1.1.0_1");
}

#[test]
fn a_prefix_in_the_download_is_refused_before_anything_is_written() {
    let root = Root::new();
    let bundle = root.download("1.0.0");
    let inside = [
        bundle.clone(),
        bundle.join("new/prefix"),
        root.path("missing/../downloads/1.0.0/new"),
        root.path("downloads/other/../1.0.0/new"),
    ];
    #[cfg(unix)]
    std::os::unix::fs::symlink(&bundle, root.path("link")).unwrap();
    let link = cfg!(unix).then(|| root.path("link/new"));
    for prefix in inside.into_iter().chain(link) {
        let refused = Installation::at(&prefix).install(&bundle).unwrap_err();
        assert!(refused.contains("in the download itself"), "{refused}");
        assert_eq!(files(&bundle), ["bin", "bundle-info"]);
    }
    let around = Installation::at(root.path("downloads"));
    around.install(&bundle).unwrap();
}

#[test]
fn only_the_installed_version_may_serve_and_only_after_an_update_has_ended() {
    let root = Root::new();
    root.install("1.0.0", "").unwrap();
    root.install("1.1.0", "").unwrap();
    let installation = root.installation();
    let program = |folder| installation.program(folder, "meta").unwrap();
    assert_eq!(installation.may_serve(&program("1.1.0_1")), Ok(()));
    let old = installation.may_serve(&program("1.0.0_1")).unwrap_err();
    assert!(old.contains("1.1.0 is the installed version"), "{old}");
    let pending = r#"{"current":"1.1.0_1",
        "update":{"to":"1.0.0_1","home":"/","databases":[],"phase":"trying"}}"#;
    root.put("prefix/versions/state.json", pending);
    for folder in ["1.0.0_1", "1.1.0_1"] {
        let refused = installation.may_serve(&program(folder)).unwrap_err();
        assert!(refused.contains("interrupted"), "{refused}");
    }
}

#[test]
fn a_folder_is_named_as_it_is_spelled() {
    let root = Root::new();
    let folder = root.place("1.5.0-rc", "");
    let installation = root.installation();
    assert!(installation.program(&folder, "meta").is_ok());
    for other in ["1.5.0-RC_1", "1.5.0-rc", "./1.5.0-rc_1", ""] {
        assert!(installation.program(other, "meta").is_err(), "{other:?}");
    }
}

#[test]
fn a_lock_is_no_longer_held_once_its_file_is_gone() {
    let root = Root::new();
    let held = root.installation().hold().unwrap();
    assert!(root.installation().hold().is_err());
    assert_eq!(held.remove(), Ok(Vec::new()));
    assert!(root.installation().hold().is_ok());
}

#[test]
fn the_launcher_and_a_version_find_their_installation() {
    let root = Root::new();
    let launcher = root.install("1.0.0", "").unwrap();
    let installation = root.installation();
    let version = installation.program("1.0.0_1", "meta").unwrap();
    assert_eq!(Installation::of_version(&version), Ok(installation.clone()));
    assert_eq!(Installation::of_launcher(&launcher), Ok(installation));
    assert!(Installation::of_launcher(&version).is_err());
    assert!(Installation::of_version(&launcher).is_err());
    assert!(Installation::of_version(Path::new("meta")).is_err());
}

#[test]
fn a_place_on_a_drive_is_named_without_the_prefix_of_windows() {
    for (real, told) in [
        (
            r"\\?\C:\Users\a b\bin\meta.exe",
            r"C:\Users\a b\bin\meta.exe",
        ),
        (
            r"\\?\UNC\server\bin\meta.exe",
            r"\\?\UNC\server\bin\meta.exe",
        ),
        ("/home/a/bin/meta", "/home/a/bin/meta"),
    ] {
        assert_eq!(plain(PathBuf::from(real)), Path::new(told));
    }
}
