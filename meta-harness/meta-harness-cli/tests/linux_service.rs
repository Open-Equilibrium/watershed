#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

#[test]
fn status_explains_retries_and_the_services_missing_folders() {
    let home = std::env::temp_dir().join(format!("service-status-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let local = home.join(".local/bin");
    let bin = home.join("installed/bin");
    let unit = home.join("systemd/user/meta-harness.service");
    for folder in [&local, &bin, unit.parent().unwrap()] {
        fs::create_dir_all(folder).unwrap();
    }
    fs::write(bin.join("liq"), "").unwrap();
    let systemctl = home.join("systemctl");
    fs::write(&systemctl, "#!/bin/sh\necho \"$STATE\"\n").unwrap();
    fs::set_permissions(systemctl, fs::Permissions::from_mode(0o700)).unwrap();
    let run = |state: &str, path: &str| {
        fs::write(&unit, format!(
            "[Service]\nExecStart=\"{}/meta\" launch\nEnvironment=\"META_HARNESS_HOME={}\"\nEnvironment=\"PATH={path}\"\n",
            bin.display(), home.display()
        )).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_meta"))
            .env_clear()
            .env("HOME", &home)
            .env("META_HARNESS_HOME", &home)
            .env("XDG_CONFIG_HOME", &home)
            .env("PATH", &home)
            .env("STATE", state)
            .arg("status")
            .output()
            .unwrap();
        assert!(!output.status.success() && output.stdout.is_empty());
        String::from_utf8(output.stderr).unwrap()
    };
    for state in ["auto-restart", "failed"] {
        let message = run(state, "/usr/bin");
        assert!(message.contains("journalctl") && message.contains("again"));
        assert!(message.contains("meta service install"));
        assert!(
            message.contains(bin.to_str().unwrap()) && message.contains(local.to_str().unwrap())
        );
    }
    let message = run("dead", &format!("{}:{}", bin.display(), local.display()));
    assert!(!message.contains("again"));
    assert!(!message.contains(bin.to_str().unwrap()) && !message.contains(local.to_str().unwrap()));
    fs::remove_dir_all(home).unwrap();
}
