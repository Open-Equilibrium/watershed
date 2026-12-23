use std::time::Duration;

use super::Dir;
use crate::config::{Checker, Diagnostic, SyntaxCheck};

fn checker() -> Checker {
    Checker {
        path: std::env::var_os("PATH"),
        timeout: Duration::from_secs(20),
    }
}

fn fine(check: &SyntaxCheck) -> bool {
    *check == SyntaxCheck::Checked(Vec::new())
}

#[cfg(unix)]
#[tokio::test]
async fn a_check_names_the_place_and_never_runs_the_code() {
    let dir = Dir::new();
    let ran = dir.join("ran");
    let path = ran.display();
    for (file, text) in [
        ("a.py", format!("open('{path}', 'w').write('ran')\n")),
        (
            "a.js",
            format!("require('fs').writeFileSync('{path}', 'ran');\n"),
        ),
        ("a.sh", format!("touch '{path}'\n")),
    ] {
        assert!(fine(&checker().check(file, &text, false).await), "{file}");
        assert!(!ran.exists(), "{file} ran");
    }
    let broken = checker().check("check.py", "x = 1\ndef f(:\n", false).await;
    assert!(
        matches!(&broken, SyntaxCheck::Checked(found) if found[0].line == 2),
        "{broken:?}"
    );
}

#[tokio::test]
async fn an_mcp_server_file_is_checked_for_its_shape_and_for_values() {
    let check = |text: &'static str| async move { checker().check("x.json", text, true).await };
    let keys_only = "{\"command\": \"gh-mcp\", \"args\": [], \"env\": {\"GITHUB_TOKEN\": null}}";
    assert!(fine(&check(keys_only).await));
    for (text, line, message) in [
        (
            "{\"command\": \"gh-mcp\",\n \"env\": {\"GITHUB_TOKEN\": \"ghp-123\"}}",
            2,
            "a person sets it there with meta config mcp set-env",
        ),
        (
            "{\"command\": \"x\", \"env\": [\"GITHUB_TOKEN\"]}",
            1,
            "a person sets them there with meta config mcp set-env",
        ),
        ("{\"command\": \"x\", \"cwd\": \"/\"}", 1, "unknown field"),
        ("{\"url\": \"ftp://x\"}", 1, "http"),
    ] {
        let SyntaxCheck::Checked(found) = check(text).await else {
            panic!("not checked");
        };
        assert!(
            matches!(&found[..], [Diagnostic { line: l, message: m, .. }]
                if *l == line && m.contains(message) && !m.contains("ghp-123")),
            "{text}: {found:?}"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn missing_interpreters_oversized_text_and_slow_checks_are_not_checked() {
    let dir = Dir::new();
    super::executable(&dir.join("bash"), "#!/bin/sh\nexec sleep 30\n");
    let slow = Checker {
        path: Some(dir.as_os_str().to_owned()),
        timeout: Duration::from_millis(300),
    };
    for (checker, file, text) in [
        (checker(), "notes.md", "# Notes".to_owned()),
        (slow.clone(), "check.py", "x = 1".to_owned()),
        (checker(), "big.py", "#".repeat(300 * 1024)),
    ] {
        let result = checker.check(file, &text, false).await;
        assert!(
            matches!(result, SyntaxCheck::NotChecked(_)),
            "{file}: {result:?}"
        );
    }
    let started = std::time::Instant::now();
    let result = slow.check("run.sh", "echo hi\n", false).await;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        matches!(&result, SyntaxCheck::NotChecked(reason) if reason.contains("longer")),
        "{result:?}"
    );
}
