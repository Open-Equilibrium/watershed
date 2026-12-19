use std::time::Duration;

use super::Dir;
use crate::config::{Checker, Diagnostic, SyntaxCheck};

type Expected = dyn Fn(&SyntaxCheck) -> bool;

fn checker() -> Checker {
    Checker {
        path: std::env::var_os("PATH"),
        timeout: Duration::from_secs(20),
    }
}

async fn check(file: &str, text: &str) -> SyntaxCheck {
    checker().check(file, text, false).await
}

fn at(line: u32, column: Option<u32>) -> impl Fn(&SyntaxCheck) -> bool {
    move |check| match check {
        SyntaxCheck::Checked(diagnostics) => diagnostics
            .first()
            .is_some_and(|d| d.line == line && d.column == column && !d.message.is_empty()),
        SyntaxCheck::NotChecked(_) => false,
    }
}

fn fine(check: &SyntaxCheck) -> bool {
    *check == SyntaxCheck::Checked(Vec::new())
}

#[cfg(unix)]
#[tokio::test]
async fn scripts_are_checked_by_their_interpreter_which_names_the_place() {
    let cases: [(&str, &str, &Expected); 9] = [
        ("check.py", "import os\nprint(os.sep)\n", &fine),
        ("check.py", "x = 1\ndef f(:\n    pass\n", &at(2, Some(7))),
        ("tool.js", "const a = 1;\nlet b = ;\n", &at(2, Some(9))),
        (
            "tool.js",
            "import fs from 'fs';\nexport const a = fs;\n",
            &fine,
        ),
        ("tool.mjs", "await Promise.resolve();\n", &fine),
        ("tool.cjs", "import fs from 'fs';\n", &at(1, Some(1))),
        ("run.sh", "echo start\nif true; then\n", &at(3, None)),
        ("run.sh", "set -eu\necho \"$HOME\"\n", &fine),
        ("data.json", "{\"a\": 1,\n \"b\": }\n", &at(2, Some(7))),
    ];
    for (file, text, expected) in cases {
        let result = check(file, text).await;
        assert!(expected(&result), "{file} {text:?}: {result:?}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_javascript_error_names_nodes_message_not_the_echoed_source_line() {
    let SyntaxCheck::Checked(found) = check("tool.js", "const a = 1;\nTypeError: a = ;\n").await
    else {
        panic!("tool.js was not checked");
    };
    assert_eq!(found[0].message, "SyntaxError: Unexpected token ';'");
}

#[cfg(unix)]
#[tokio::test]
async fn a_check_never_runs_the_code() {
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
        assert!(fine(&check(file, &text).await), "{file}");
        assert!(!ran.exists(), "{file} ran");
    }
}

#[tokio::test]
async fn an_mcp_server_file_is_checked_for_its_shape_and_for_values() {
    let check =
        |text: &'static str| async move { checker().check("github.json", text, true).await };
    assert!(fine(
        &check("{\"command\": \"gh-mcp\", \"args\": [], \"env\": {\"GITHUB_TOKEN\": null}}").await
    ));
    assert!(fine(
        &check("{\"url\": \"https://mcp.example.com\", \"headers\": {\"Authorization\": null}}")
            .await
    ));
    let SyntaxCheck::Checked(found) =
        check("{\"command\": \"gh-mcp\",\n \"env\": {\"GITHUB_TOKEN\": \"ghp-123\"}}").await
    else {
        panic!("not checked");
    };
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].line, 2);
    assert!(
        found[0].message.contains("set-env") && !found[0].message.contains("ghp-123"),
        "{found:?}"
    );
    for (text, message) in [
        ("{\"command\": \"x\", \"cwd\": \"/\"}", "unknown field"),
        ("{\"url\": \"ftp://x\"}", "http"),
        (
            "{\"command\": \"x\", \"env\": {\"BAD KEY\": null}}",
            "variable",
        ),
        ("[\"x\", [], {\"GITHUB_TOKEN\": null}]", "object"),
    ] {
        let SyntaxCheck::Checked(found) = checker().check("x.json", text, true).await else {
            panic!("not checked");
        };
        assert!(
            matches!(&found[..], [Diagnostic { line: 1, message: m, .. }] if m.contains(message)),
            "{text}: {found:?}"
        );
    }
}

#[tokio::test]
async fn other_files_missing_interpreters_and_oversized_text_are_not_checked() {
    let empty = Dir::new();
    let bare = Checker {
        path: Some(empty.as_os_str().to_owned()),
        timeout: Duration::from_secs(5),
    };
    for (checker, file, text) in [
        (checker(), "notes.md", "# Notes".to_owned()),
        (bare.clone(), "check.py", "x = 1".to_owned()),
        (bare.clone(), "tool.js", "x = 1".to_owned()),
        (bare.clone(), "run.sh", "x=1".to_owned()),
        (bare, "setup.ps1", "$x = 1".to_owned()),
        (checker(), "big.py", "#".repeat(300 * 1024)),
    ] {
        let result = checker.check(file, &text, false).await;
        assert!(
            matches!(result, SyntaxCheck::NotChecked(_)),
            "{file}: {result:?}"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_check_that_takes_too_long_is_stopped() {
    let dir = Dir::new();
    super::executable(&dir.join("bash"), "#!/bin/sh\nexec sleep 30\n");
    let slow = Checker {
        path: Some(dir.as_os_str().to_owned()),
        timeout: Duration::from_millis(300),
    };
    let started = std::time::Instant::now();
    let result = slow.check("run.sh", "echo hi\n", false).await;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        matches!(&result, SyntaxCheck::NotChecked(reason) if reason.contains("longer")),
        "{result:?}"
    );
}
