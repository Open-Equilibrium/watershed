use rusqlite::Connection;

use super::Dir;
use crate::hosts::{self, Access, ClientKind};
use crate::store::Store;

const MINUTE: u64 = 60_000;

fn store() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(hosts::SCHEMA).unwrap();
    db
}

fn kind_of(db: &Connection, token: &str) -> Option<ClientKind> {
    hosts::client(db, token).unwrap().map(|(kind, _, _)| kind)
}

#[test]
fn a_pairing_code_pairs_once_within_five_minutes_and_at_most_five_are_live() {
    let db = store();
    let code = hosts::invite(&db, ClientKind::Device, Access::Auto, 0).unwrap();
    let typed = code.replace('-', "").to_lowercase();
    assert!(hosts::pair(&db, &typed, "phone", MINUTE).is_ok());
    assert!(hosts::pair(&db, &code, "tablet", MINUTE).is_err(), "used");
    let invite = |at| hosts::invite(&db, ClientKind::Host, Access::Auto, at);
    let codes = [(); 5].map(|()| invite(10 * MINUTE).unwrap());
    assert!(invite(10 * MINUTE).is_err());
    assert!(hosts::pair(&db, &codes[0], "tablet", 15 * MINUTE).is_err());
    assert!(invite(15 * MINUTE).is_ok());
}

#[test]
fn a_token_admits_the_kind_of_client_that_paired_with_it_until_revoked() {
    let db = store();
    let device = hosts::invite(&db, ClientKind::Device, Access::Auto, 0).unwrap();
    let host = hosts::invite(&db, ClientKind::Host, Access::Auto, 0).unwrap();
    let device_token = hosts::pair(&db, &device, "phone", 0).unwrap().0;
    let host_token = hosts::pair(&db, &host, "other", 0).unwrap().0;
    assert_eq!(device_token.len(), 64);
    assert_eq!(kind_of(&db, &device_token), Some(ClientKind::Device));
    assert_eq!(kind_of(&db, &host_token), Some(ClientKind::Host));
    assert_eq!(kind_of(&db, &device_token[..63]), None);
    assert!(hosts::revoke(&db, "phone").unwrap());
    assert_eq!(kind_of(&db, &device_token), None);
    assert!(!hosts::revoke(&db, "phone").unwrap());

    hosts::pin_t3_label(&db, "other", "Laptop").unwrap();
    db.execute_batch(
        "CREATE TRIGGER refuse BEFORE DELETE ON client BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    )
    .unwrap();
    assert!(hosts::revoke(&db, "other").is_err());
    let labels = hosts::held_t3_labels(&db, "someone").unwrap();
    assert_eq!(labels.len(), 1, "a revoke that failed changes nothing");
}

#[test]
fn each_paired_host_gets_its_own_t3_label_and_holds_only_the_others() {
    let db = store();
    assert_eq!(
        hosts::pin_t3_label(&db, "alpha", "Laptop").unwrap(),
        "Laptop"
    );
    assert_eq!(
        hosts::pin_t3_label(&db, "beta", "Laptop").unwrap(),
        "Laptop 2"
    );
    assert_eq!(
        hosts::pin_t3_label(&db, "beta", "Laptop ").unwrap(),
        "Laptop 2"
    );
    assert!(hosts::pin_t3_label(&db, "beta", "Desk").is_err());
    let label = hosts::link_session_label;
    assert_eq!(
        hosts::held_t3_labels(&db, "beta").unwrap(),
        [label("Laptop")]
    );
    let long = "L".repeat(120);
    let first = hosts::pin_t3_label(&db, "gamma", &long).unwrap();
    let second = hosts::pin_t3_label(&db, "delta", &long).unwrap();
    assert_ne!(label(&first), label(&second));
}

#[test]
fn the_remote_port_is_kept_until_remote_access_is_turned_off() {
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let db = store.db();
    let kept = |port| {
        hosts::set_remote_port(&db, port).unwrap();
        hosts::remote_port(&db).unwrap()
    };
    assert_eq!(kept(Some(4100)), Some(4100));
    assert_eq!(kept(Some(4200)), Some(4200));
    assert_eq!(kept(None), None);
}

#[cfg(unix)]
#[tokio::test]
async fn host_listing_uses_the_verified_t3_even_when_path_differs() {
    if std::env::var_os("RUN_T3_PATH_TEST").is_none() {
        let dir = Dir::new();
        let other = Dir::new();
        super::executable(
            &dir.join("t3"),
            &format!(
                "#!/bin/sh\ncase \"$*\" in\n--version) echo 't3 v{}';;\n'environment list --json') echo '[]'; : > listed;;\n*) exit 1;;\nesac\n",
                crate::t3_version()
            ),
        );
        super::executable(
            &other.join("t3"),
            "#!/bin/sh\necho 'PATH selected the wrong T3' >&2\nexit 1\n",
        );
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tests::hosts::host_listing_uses_the_verified_t3_even_when_path_differs"
                ])
                .current_dir(&*dir)
                .env("RUN_T3_PATH_TEST", "1")
                .env("PATH", &*other)
                .status()
                .unwrap()
                .success()
        );
        assert!(dir.join("listed").exists());
        return;
    }
    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let binary = std::path::PathBuf::from("t3");
    let verified = crate::t3::verified(&binary).await.unwrap();
    let links = hosts::Links::new("local".into(), &verified, home.to_path_buf());
    links.list(&store).await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn retargeting_the_t3_link_cannot_redirect_verified_commands() {
    use std::os::unix::fs::symlink;

    let home = Dir::new();
    let store = Store::open(&home.join("meta-harness.sqlite")).unwrap();
    let binary = home.join("t3");
    let pinned = home.join("pinned");
    let other = home.join("other");
    super::executable(
        &pinned,
        &format!(
            r#"#!/bin/sh
case "$*" in
    --version) echo 't3 v{}';;
    'environment list --json') echo '[]';;
    'auth session list --json') : > "$T3CODE_HOME/migrated";;
    *) exit 1;;
esac
"#,
            crate::t3_version()
        ),
    );
    super::executable(
        &other,
        "#!/bin/sh\n: > \"$T3CODE_HOME/redirected\"\nexit 1\n",
    );
    symlink(&pinned, &binary).unwrap();
    let verified = crate::t3::verified(&binary).await.unwrap();
    let links = hosts::Links::new("local".into(), &verified, home.to_path_buf());
    std::fs::remove_file(&binary).unwrap();
    symlink(&other, &binary).unwrap();
    links.list(&store).await.unwrap();
    crate::t3::migrate(&verified, &home).await.unwrap();
    assert!(home.join("migrated").exists());
    verified.recheck().await.unwrap();
    std::fs::rename(&pinned, home.join("original")).unwrap();
    symlink(&other, &pinned).unwrap();
    assert!(links.list(&store).await.is_err());
    assert!(!home.join("redirected").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_refusal_keeps_the_input_private() {
    let dir = Dir::new();
    let binary = super::fake_t3(&dir.join("t3"), "cat >&2; exit 1").await;
    let cli = crate::t3::Cli::new(binary, dir.to_path_buf());
    let refused = cli
        .link("https://desk.test", "example-input", "auto", "Desk")
        .await
        .unwrap_err();
    assert!(!refused.contains("example-input"));
}
