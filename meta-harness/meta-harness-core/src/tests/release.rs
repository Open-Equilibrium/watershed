use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use sha2::Digest;

use crate::release::{RecoveryNotice, ReleaseKeys, ReleaseStatement, Version};
use crate::util::hex;

pub(super) struct Keys {
    pub release: Ed25519KeyPair,
    pub recovery: Ed25519KeyPair,
}

impl Keys {
    pub(super) fn new() -> Self {
        Self {
            release: key(),
            recovery: key(),
        }
    }

    pub(super) fn built_in(&self) -> ReleaseKeys {
        ReleaseKeys {
            release: public(&self.release),
            recovery: public(&self.recovery),
        }
    }

    pub(super) fn release(&self, statement: &Value) -> Result<ReleaseStatement, String> {
        self.built_in()
            .release_statement(&signed(statement, &self.release), None)
    }

    fn notice(&self, statement: &Value) -> RecoveryNotice {
        self.built_in()
            .recovery_notice(&signed(statement, &self.recovery))
            .unwrap()
    }
}

fn key() -> Ed25519KeyPair {
    Ed25519KeyPair::generate().unwrap()
}

fn public(key: &Ed25519KeyPair) -> [u8; 32] {
    key.public_key().as_ref().try_into().unwrap()
}

pub(super) fn signed(statement: &Value, key: &Ed25519KeyPair) -> Vec<u8> {
    let statement = statement.to_string();
    let signature = STANDARD.encode(key.sign(statement.as_bytes()));
    json!({"statement": statement, "signature": signature})
        .to_string()
        .into_bytes()
}

pub(super) fn statement(version: &str) -> Value {
    json!({
        "format": "watershed-release-1",
        "product": "meta-harness",
        "version": version,
        "api_version": 51,
        "files": {"linux-x64": {
            "name": format!("meta-harness-{version}-linux-x64.tar.gz"),
            "size": 7,
            "unpacked": 7,
            "sha256": hex(&sha2::Sha256::digest(b"archive")),
        }},
    })
}

pub(super) fn recovery(number: u64, release: &Ed25519KeyPair) -> Value {
    json!({
        "format": "watershed-recovery-1",
        "number": number,
        "release_key": STANDARD.encode(public(release)),
        "withdrawn": [],
    })
}

fn named(name: &str) -> Result<ReleaseStatement, String> {
    let mut statement = statement("1.4.0");
    statement["files"]["linux-x64"]["name"] = json!(name);
    Keys::new().release(&statement)
}

fn version(text: &str) -> Version {
    text.parse().unwrap()
}

#[test]
fn recorded_statements_and_notices_stay_readable() {
    let recorded = |seed: u8| public(&Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap());
    let keys = ReleaseKeys {
        release: recorded(1),
        recovery: recorded(2),
    };
    let release = keys
        .release_statement(include_bytes!("release-statement-1.json"), None)
        .unwrap();
    assert_eq!(release.version, version("1.4.0"));
    assert_eq!(release.api_version, 51);
    let file = release.newer_file(version("1.3.9"), "win32-x64").unwrap();
    assert_eq!(file.name, "meta-harness-1.4.0-win32-x64.tar.gz");
    assert!(file.check(&b"archive"[..]).is_ok());

    let notice = keys
        .recovery_notice(include_bytes!("recovery-notice-1.json"))
        .unwrap();
    let replaced = keys
        .release_statement(include_bytes!("release-statement-1.json"), Some(&notice))
        .unwrap_err();
    assert!(replaced.contains("not signed"));
}

#[test]
fn only_the_release_key_signs_a_release() {
    let keys = Keys::new();
    let statement = statement("1.4.0");
    assert!(keys.release(&statement).is_ok());
    for other in [&key(), &keys.recovery] {
        let refused = keys
            .built_in()
            .release_statement(&signed(&statement, other), None);
        assert_eq!(
            refused.unwrap_err(),
            "The release statement is not signed with the release key."
        );
    }
}

#[test]
fn a_statement_changed_after_signing_is_refused() {
    let keys = Keys::new();
    let sent = String::from_utf8(signed(&statement("1.4.0"), &keys.release)).unwrap();
    let changed = sent.replace("1.4.0", "1.5.0");
    assert_ne!(sent, changed);
    assert!(
        keys.built_in()
            .release_statement(changed.as_bytes(), None)
            .unwrap_err()
            .contains("not signed")
    );
    for broken in ["", "{}", &sent[..sent.len() - 1]] {
        assert_eq!(
            keys.built_in()
                .release_statement(broken.as_bytes(), None)
                .unwrap_err(),
            "The release statement is damaged."
        );
    }
}

#[test]
fn a_statement_for_something_else_is_refused_despite_its_signature() {
    let keys = Keys::new();
    let with = |field: &str, value: Value| {
        let mut statement = statement("1.4.0");
        statement[field] = value;
        keys.release(&statement).unwrap_err()
    };
    assert_eq!(
        with("format", json!("watershed-release-2")),
        "The release statement has a form this Meta-Harness does not know. Install the release by hand."
    );
    assert_eq!(
        with("product", json!("liquid")),
        "The release statement is for liquid, not for Meta-Harness."
    );
    let notice = signed(&recovery(1, &keys.release), &keys.release);
    assert!(
        keys.built_in()
            .release_statement(&notice, None)
            .unwrap_err()
            .contains("a form")
    );
}

#[test]
fn a_statement_may_say_more_than_this_version_knows() {
    let keys = Keys::new();
    let mut statement = statement("1.4.0");
    statement["notes"] = json!("later addition");
    assert!(keys.release(&statement).is_ok());
}

#[test]
fn a_file_name_cannot_leave_its_folder() {
    for name in [
        "", ".", "..", "../meta", "a/b", "a\\b", "/etc/x", "C:x", "a b", ".x", "x.",
    ] {
        assert_eq!(
            named(name).unwrap_err(),
            "The release statement is damaged.",
            "{name:?}"
        );
    }
}

#[test]
fn a_file_name_is_never_a_windows_device() {
    for name in ["NUL", "con", "Prn.txt", "aux.zip", "COM1", "lpt9.tar.gz"] {
        assert_eq!(
            named(name).unwrap_err(),
            "The release statement is damaged.",
            "{name:?}"
        );
    }
    for name in ["console.zip", "COM", "com10", "lpt-1", "x.nul"] {
        assert!(named(name).is_ok(), "{name:?}");
    }
}

#[test]
fn only_a_newer_version_with_a_file_for_the_platform_is_installed() {
    let release = Keys::new().release(&statement("1.10.0")).unwrap();
    assert!(release.newer_file(version("1.9.9"), "linux-x64").is_ok());
    for installed in ["1.10.0", "1.10.1", "2.0.0"] {
        assert_eq!(
            release
                .newer_file(version(installed), "linux-x64")
                .unwrap_err(),
            format!("Meta-Harness 1.10.0 is not newer than the installed {installed}.")
        );
    }
    assert_eq!(
        release
            .newer_file(version("1.9.9"), "darwin-arm64")
            .unwrap_err(),
        "Meta-Harness 1.10.0 has no file for darwin-arm64."
    );
}

#[test]
fn a_version_is_three_plain_numbers() {
    assert_eq!(version("0.10.2").to_string(), "0.10.2");
    for wrong in [
        "",
        "1",
        "1.2",
        "1.2.3.4",
        "1.2.x",
        "01.2.3",
        "+1.2.3",
        "1.2.3-rc.1",
        "1.2.3 ",
        "1..3",
        "1.2.99999999999999999999",
    ] {
        assert!(wrong.parse::<Version>().is_err(), "{wrong:?}");
    }
}

#[test]
fn a_changed_file_is_refused() {
    let release = Keys::new().release(&statement("1.4.0")).unwrap();
    let file = release.newer_file(version("1.3.0"), "linux-x64").unwrap();
    assert!(file.check(&b"archive"[..]).is_ok());
    for changed in [&b"arch1ve"[..], b"archiv", b"archive+", b""] {
        assert_eq!(
            file.check(changed).unwrap_err(),
            "meta-harness-1.4.0-linux-x64.tar.gz is not the file that was released."
        );
    }
}

#[test]
fn a_file_of_another_length_than_signed_is_refused() {
    for size in [6, 8, 1_000_000] {
        let mut statement = statement("1.4.0");
        statement["files"]["linux-x64"]["size"] = json!(size);
        let release = Keys::new().release(&statement).unwrap();
        let file = release.newer_file(version("1.3.0"), "linux-x64").unwrap();
        assert!(file.check(&b"archive"[..]).is_err(), "{size}");
    }
}

#[test]
fn a_release_beyond_the_limits_is_refused_before_it_is_fetched() {
    const GIB: u64 = 1024 * 1024 * 1024;
    let chosen = |field: &str, value: u64| {
        let mut statement = statement("1.4.0");
        statement["files"]["linux-x64"][field] = json!(value);
        let release = Keys::new().release(&statement).unwrap();
        let file = release.newer_file(version("1.3.0"), "linux-x64");
        file.map(|_| ())
            .map_err(|refused| refused.contains("by hand"))
    };
    for (field, most) in [("size", GIB), ("unpacked", 2 * GIB)] {
        assert_eq!(chosen(field, most), Ok(()));
        assert_eq!(chosen(field, most + 1), Err(true));
    }
}

#[test]
fn an_endless_file_is_refused_after_its_size() {
    let release = Keys::new().release(&statement("1.4.0")).unwrap();
    let file = release.newer_file(version("1.3.0"), "linux-x64").unwrap();
    let mut content = Endless(0);
    assert!(file.check(&mut content).is_err());
    assert!(content.0 < 1024 * 1024, "{} bytes read", content.0);
}

struct Endless(usize);

impl std::io::Read for Endless {
    fn read(&mut self, part: &mut [u8]) -> std::io::Result<usize> {
        self.0 += part.len();
        assert!(self.0 < 64 * 1024 * 1024, "the file is read without an end");
        Ok(part.len())
    }
}

#[test]
fn the_recovery_key_replaces_the_release_key() {
    let keys = Keys::new();
    let next = key();
    let notice = keys.notice(&recovery(1, &next));
    let release = self::statement("1.4.0");
    let checked = |by: &Ed25519KeyPair| {
        keys.built_in()
            .release_statement(&signed(&release, by), Some(&notice))
    };
    assert!(checked(&next).is_ok());
    assert!(checked(&keys.release).unwrap_err().contains("not signed"));
    assert!(checked(&keys.recovery).unwrap_err().contains("not signed"));
}

#[test]
fn the_recovery_key_never_becomes_the_release_key() {
    let keys = Keys::new();
    let sent = signed(&recovery(1, &keys.recovery), &keys.recovery);
    assert_eq!(
        keys.built_in().recovery_notice(&sent).unwrap_err(),
        "The recovery notice is damaged."
    );
}

#[test]
fn a_recovery_notice_always_names_the_release_key() {
    let keys = Keys::new();
    let mut statement = recovery(2, &keys.release);
    statement.as_object_mut().unwrap().remove("release_key");
    let sent = signed(&statement, &keys.recovery);
    assert_eq!(
        keys.built_in().recovery_notice(&sent).unwrap_err(),
        "The recovery notice is damaged."
    );
}

#[test]
fn a_withdrawn_version_is_refused() {
    let keys = Keys::new();
    let mut statement = recovery(1, &keys.release);
    statement["withdrawn"] = json!(["1.4.0"]);
    let notice = keys.notice(&statement);
    let checked = |version: &str| {
        let sent = signed(&self::statement(version), &keys.release);
        keys.built_in().release_statement(&sent, Some(&notice))
    };
    assert_eq!(
        checked("1.4.0").unwrap_err(),
        "Meta-Harness 1.4.0 was withdrawn."
    );
    assert!(checked("1.4.1").is_ok());
}

#[test]
fn only_the_recovery_key_signs_a_recovery_notice() {
    let keys = Keys::new();
    let read = |statement: &Value, by: &Ed25519KeyPair| {
        keys.built_in()
            .recovery_notice(&signed(statement, by))
            .unwrap_err()
    };
    for other in [&key(), &keys.release] {
        assert_eq!(
            read(&recovery(1, &keys.release), other),
            "The recovery notice is not signed with the recovery key."
        );
    }
    assert_eq!(
        read(&statement("1.4.0"), &keys.recovery),
        "The recovery notice has a form this Meta-Harness does not know. Install the release by hand."
    );
}

#[test]
fn the_highest_of_many_recovery_notices_at_once_is_kept() {
    let (keys, home) = (Keys::new(), super::Dir::new());
    let built_in = keys.built_in();
    let highest = |sent: Option<&[u8]>| {
        let known = built_in.newest_recovery_notice(&home, sent).unwrap();
        known.map(|notice| notice.number)
    };
    for round in 0..20 {
        std::thread::scope(|threads| {
            for number in 1..=8 {
                let number = round * 8 + number;
                let sent = signed(&recovery(number, &keys.release), &keys.recovery);
                threads.spawn(move || assert!(highest(Some(&sent)) >= Some(number)));
            }
        });
        assert_eq!(highest(None), Some(round * 8 + 8));
    }
}

#[test]
fn a_host_keeps_the_highest_recovery_notice_it_has_seen() {
    let (keys, home) = (Keys::new(), super::Dir::new());
    let numbered = |number: u64, withdrawn: &str| {
        let mut statement = recovery(number, &keys.release);
        statement["withdrawn"] = json!([withdrawn]);
        (
            signed(&statement, &keys.recovery),
            Some(keys.notice(&statement)),
        )
    };
    let seen = |sent: Option<&[u8]>| keys.built_in().newest_recovery_notice(&home, sent);
    assert_eq!(seen(None), Ok(None));
    let (second, known) = numbered(2, "1.4.0");
    for sent in [&second, &numbered(1, "1.0.0").0, &numbered(2, "1.0.0").0] {
        assert_eq!(seen(Some(sent)), Ok(known.clone()));
        assert_eq!(seen(None), Ok(known.clone()));
    }
    assert!(seen(Some(b"{}")).is_err());
    assert_eq!(seen(None), Ok(known));
    let (third, newer) = numbered(3, "1.0.0");
    assert_eq!(seen(Some(&third)), Ok(newer.clone()));
    assert_eq!(seen(None), Ok(newer));
    super::put(home.join("recovery-notice.json"), "damaged");
    assert!(seen(None).is_err() && seen(Some(&third)).is_err());
}
