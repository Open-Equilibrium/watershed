use std::io::{BufRead as _, BufReader, Read as _, Seek as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use reqwest::Certificate;
use serde_json::{Value, json};
use sha2::Digest;

use super::release::{Keys, recovery, signed, statement};
use crate::release::{ReleaseSource, ReleaseStatement, Version};
use crate::util::hex;

struct Server {
    process: Child,
    source: ReleaseSource,
    keys: Keys,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Server {
    fn start(folder: &Path) -> Self {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/release_server.py");
        let mut process = Command::new("/usr/bin/python3")
            .arg(script)
            .arg(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut told = String::new();
        let output = process.stdout.take().unwrap();
        BufReader::new(output).read_line(&mut told).unwrap();
        let told: Value = serde_json::from_str(&told).unwrap();
        let text = |name: &str| told[name].as_str().unwrap().to_owned();
        let certificate = Certificate::from_pem(text("certificate").as_bytes()).unwrap();
        let keys = Keys::new();
        let source = ReleaseSource::new(&text("address"), keys.built_in(), Some(certificate));
        Self {
            process,
            source: source.unwrap(),
            keys,
        }
    }
}

fn put(folder: &Path, name: &str, content: &[u8]) {
    let file = folder.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, content).unwrap();
}

#[tokio::test]
async fn a_release_is_fetched_within_its_limits_and_only_over_https() {
    let dir = super::Dir::new();
    let (served, home) = (dir.join("served"), dir.join("home"));
    std::fs::create_dir_all(&home).unwrap();
    put(&served, "latest", b"1.2.0");
    let server = Server::start(&served);
    let keys = &server.keys;
    let newest = async || server.source.statement(&home, None).await;
    let refused = |answer: Result<ReleaseStatement, String>, reason: &str| {
        let error = answer.unwrap_err();
        assert!(error.contains(reason), "{error}");
    };
    refused(newest().await, "There is no release");

    let archive = b"the archive";
    let platform = "linux-x64";
    let name = "archive.tar.gz";
    let mut told = statement("1.2.0");
    told["files"] = json!({platform: {"name": name, "size": archive.len(), "unpacked": 1,
        "sha256": hex(&sha2::Sha256::digest(archive))}});
    let place = "download/v1.2.0";
    let put_text = |file: &str, content: &[u8]| put(&served, &format!("{place}/{file}"), content);
    put_text("release-statement.json", &signed(&told, &keys.release));
    let release = newest().await.unwrap();
    let wanted: Version = "1.2.0".parse().unwrap();
    assert_eq!(release.version, wanted);
    let exact = server.source.statement(&home, Some(wanted)).await;
    assert_eq!(exact.unwrap(), release);
    let missing = server.source.statement(&home, "1.3.0".parse().ok()).await;
    refused(missing, "There is no Meta-Harness 1.3.0");
    put(
        &served,
        "download/v1.1.0/release-statement.json",
        &signed(&told, &keys.release),
    );
    let other = server.source.statement(&home, "1.1.0".parse().ok()).await;
    refused(other, "is for 1.2.0");

    let file = release
        .newer_file("1.1.0".parse().unwrap(), platform)
        .unwrap();
    let folder = home.join("update");
    let download = async || server.source.download(wanted, file, &folder).await;
    assert!(download().await.unwrap_err().contains("missing"));
    put_text(name, archive);
    for _ in 0..2 {
        let mut fetched = download().await.unwrap();
        let mut content = Vec::new();
        fetched.rewind().unwrap();
        fetched.read_to_end(&mut content).unwrap();
        assert_eq!(content, archive);
    }
    put_text(name, b"the archive and more");
    assert!(
        download()
            .await
            .unwrap_err()
            .contains("larger than was signed")
    );
    put_text(
        &format!("{name}.elsewhere"),
        b"http://127.0.0.1:1/archive.tar.gz",
    );
    assert!(download().await.unwrap_err().contains("scheme"));

    put_text("recovery-notice.json", &vec![b' '; 64 * 1024 + 1]);
    refused(newest().await, "larger than 64 KiB");
    let mut withdrawn = recovery(1, &keys.release);
    withdrawn["withdrawn"] = json!(["1.2.0"]);
    put_text("recovery-notice.json", &signed(&withdrawn, &keys.recovery));
    refused(newest().await, "was withdrawn");
    std::fs::remove_file(served.join(place).join("recovery-notice.json")).unwrap();
    refused(newest().await, "was withdrawn");
}

#[test]
fn a_build_without_release_keys_says_so() {
    let refused = ReleaseSource::built_in().err().unwrap();
    assert!(refused.contains("no release keys") && refused.contains("nothing was changed"));
}
