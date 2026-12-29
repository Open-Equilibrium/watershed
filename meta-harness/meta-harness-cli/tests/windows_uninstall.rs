#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::process::Command;

use meta_harness_launcher::Installation;

#[path = "../../meta-harness-core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

fn put(path: &Path, program: bool) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    if program {
        std::fs::copy(env!("CARGO_BIN_EXE_meta"), path).unwrap();
    } else {
        std::fs::write(path, "1.0.0\nwin32-x64\n").unwrap();
    }
}

#[test]
fn uninstall_removes_the_version_it_runs_from() {
    let dir = common::tempdir::Dir::new();
    let bundle = dir.path().join("download");
    for name in [
        "bin/meta",
        "bin/liq",
        "bin/meta-launcher",
        "lib/meta-harness/t3-0/t3",
    ] {
        put(&bundle.join(format!("{name}.exe")), true);
    }
    put(&bundle.join("bundle-info"), false);
    let home = dir.path().join("home");
    let data = home.join("kept");
    put(&data, false);
    let prefix = dir.path().join("prefix");
    let installation = Installation::at(&prefix);
    let prepared = installation.prepare_install(&bundle, || Ok(()));
    prepared.unwrap().install().unwrap();
    let state = installation.state().unwrap().unwrap();
    let program = installation.program(&state.current, "meta").unwrap();
    let removed = Command::new(program)
        .arg("uninstall")
        .env("META_HARNESS_HOME", &home)
        .env("LOCALAPPDATA", dir.path().join("local"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&[removed.stdout, removed.stderr].concat()).into_owned();
    assert!(removed.status.success(), "{said}");
    assert!(!said.contains("stays, because"), "{said}");
    assert!(!prefix.exists(), "{said}");
    assert!(data.is_file());
}
