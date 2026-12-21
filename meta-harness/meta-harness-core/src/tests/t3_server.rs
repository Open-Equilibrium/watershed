use std::path::Path;
use std::time::Duration;

#[cfg(unix)]
use super::{Dir, executable, read};
use crate::t3::server::{Server, listening_origin};
use crate::t3::t3_version;

#[cfg(unix)]
#[tokio::test]
async fn a_server_that_ends_during_its_start_is_started_again() {
    let dir = Dir::new();
    let home = dir.join("home");
    std::fs::create_dir_all(home.join("userdata")).unwrap();
    let binary = dir.join("t3");
    executable(
        &binary,
        &format!(
            "#!/bin/sh\n\
             [ \"$1\" = serve ] || exit 1\n\
             echo start >> \"$T3CODE_HOME/../starts\"\n\
             if [ ! -e \"$T3CODE_HOME/../started\" ]; then : > \"$T3CODE_HOME/../started\"; exit 1; fi\n\
             printf '{{\"pid\":%s,\"serverVersion\":\"{version}\",\"origin\":\"http://127.0.0.1:1\"}}' $$ \
             > \"$T3CODE_HOME/userdata/server-runtime.json\"\n\
             exec sleep 30\n",
            version = t3_version(),
        ),
    );

    let started = std::time::Instant::now();
    let mut server = Server::start(&binary, &home)
        .await
        .expect("the second start serves");
    assert_eq!(server.origin, "http://127.0.0.1:1");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(
        read(&dir.join("starts")).lines().count(),
        2,
        "started again once"
    );
    server.stop().await;
    executable(&binary, "#!/bin/sh\nexit 1\n");
    assert!(
        Server::start(&binary, &home)
            .await
            .is_err_and(|e| e.contains("ended 3 times"))
    );
}

#[test]
fn a_stale_pid_counts_as_t3_only_when_it_serves_the_folder_with_the_binary() {
    let (binary, home) = (Path::new("/x/t3"), Path::new("/data/a"));
    let arguments = [
        "serve",
        "--host",
        "127.0.0.1",
        "--no-browser",
        "--base-dir",
        home.to_str().unwrap(),
    ];
    let prefix = format!("/x/t3 {}", arguments.join(" "));
    for (command, runs) in [
        (prefix.as_str(), true),
        (&prefix.replace("/data/a", "/data/b"), false),
        (&format!("{prefix}2"), false),
        (&prefix.replace("t3", "t3backup"), false),
        ("/x/t3-helper serve --other", false),
        ("/x/t3 auth session issue", false),
    ] {
        assert_eq!(
            crate::platform::matches_command(command, binary, &arguments),
            runs,
            "{command}"
        );
    }
}

#[test]
fn a_failed_executable_lookup_is_never_identity_evidence() {
    let binary = std::env::current_exe().unwrap();
    let missing = Path::new("missing-t3-executable");
    assert!(crate::platform::same_image(Some(binary.as_path()), &binary));
    assert!(!crate::platform::same_image(None, &binary));
    assert!(!crate::platform::same_image(Some(missing), missing));
    assert!(!crate::platform::same_image(Some(missing), &binary));
}

#[test]
fn a_server_of_another_release_fails_at_once_naming_both() {
    let text = r#"{"pid":7,"serverVersion":"0.0.0","origin":"http://127.0.0.1:1"}"#;
    assert_eq!(
        listening_origin(text, Some(7)),
        Err(format!(
            "The t3 executable runs T3 0.0.0; Meta-Harness needs {}",
            t3_version()
        ))
    );
}

#[test]
fn t3_stays_on_loopback_and_publishes_itself_through_tailscale_serve() {
    let args = crate::t3::server::serve_args();
    assert!(args.contains(&"--tailscale-serve"), "{args:?}");
    let host = args
        .iter()
        .position(|arg| *arg == "--host")
        .map(|at| args[at + 1]);
    assert_eq!(host, Some("127.0.0.1"), "{args:?}");
}
