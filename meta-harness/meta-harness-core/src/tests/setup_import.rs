use super::{config::Fixture, put};
use crate::{Submission, review_import};
use std::fs;

const CODEX: &str = concat!(".codex", "/config.toml");

fn review(f: &Fixture, answers: &[&str]) -> (String, Option<Submission>) {
    let mut shown = String::new();
    let mut answers = answers.iter();
    let proposal = review_import(
        &f.dir().canonicalize().unwrap(),
        &f.store.current().unwrap(),
        |prompt| {
            shown.push_str(prompt);
            Ok(answers.next().copied().unwrap_or("").to_owned())
        },
    )
    .unwrap();
    assert!(!shown.contains("UNSEEN"));
    assert!(!serde_json::to_string(&proposal).unwrap().contains("UNSEEN"));
    (shown, proposal)
}

#[test]
fn setup_import_reviews_one_proposal_and_repeats_against_the_approved_revision() {
    let f = Fixture::new();
    let write = |path: &str, text: &str| put(f.dir().join(path), text);
    write(".claude/CLAUDE.md", "Start here");
    write(".codex/AGENTS.override.md", "Use the override");
    write(".codex/AGENTS.md", "UNSEEN");
    write(".codex/skills/guide/SKILL.md", "Read the guide");
    write(".codex/skills/guide/doc/a.txt", "Details");
    write(
        ".claude.json",
        r#"{"projects":{"mcpServers":{"bad":{"command":"UNSEEN"}}},"mcpServers":{"build":{"type":"stdio","command":"builder","env":{"API_KEY":"UNSEEN"}},"web":{"type":"http","url":"https://example.org/mcp","headers":{"Authorization":"UNSEEN"}}}}"#,
    );
    write(
        CODEX,
        r#"
model="UNSEEN"
[mcp_servers.local]
command="npx"
args=["-y","@example/docs-mcp@1.2.3","--stdio","--headless"]
env={B="UNSEEN"}
env_vars=["C"]
[mcp_servers.docs]
url="https://docs.example.org"
http_headers={X="UNSEEN"}
env_http_headers={Y="UNSEEN"}
"#,
    );
    let answers = ["both", "1 2 3 4 5 6 7", "propose"];
    let (shown, submission) = review(&f, &answers);
    for expected in [
        "Start here",
        "Use the override",
        "Details",
        "meta config mcp set-env build API_KEY",
        "set-header web Authorization",
        "set-env local B",
        "set-env local C",
        "set-header docs X",
        "set-header docs Y",
    ] {
        assert!(shown.contains(expected), "{expected} missing from {shown}");
    }
    let submission = submission.unwrap();
    assert_eq!(submission.changes.len(), 7);
    let id = f.store.submit("cli", "import", submission).unwrap();
    assert_eq!(f.store.current().unwrap().revision, 0);
    let approved = f.store.approve("cli", id, |_| Ok(())).unwrap();
    assert_eq!(approved.blocks.skills["guide"]["doc/a.txt"], "Details");
    assert!(review(&f, &answers).1.is_none());
    fs::remove_file(f.dir().join(".claude/CLAUDE.md")).unwrap();
    write(".codex/skills/guide/doc/a.txt", "New details");
    assert!(review(&f, &["both", "1", "no"]).1.is_none());
    let (shown, next) = review(&f, &["both", "1", "propose"]);
    assert!(shown.contains("changed doc/a.txt"));
    assert_eq!(next.unwrap().changes.len(), 1);
    fs::remove_file(f.dir().join(".codex/skills/guide/doc/a.txt")).unwrap();
    assert!(review(&f, &answers).1.is_none());
    f.store
        .remember_key("build", crate::ValueKind::Env, "API_KEY")
        .unwrap();
    write(
        ".claude.json",
        r#"{"mcpServers":{"build":{"command":"different","env":{"API_KEY":"UNSEEN"}}}}"#,
    );
    let (shown, declined) = review(&f, &["claude", "1", "propose"]);
    assert!(shown.contains("lose") && shown.contains("API_KEY"));
    assert!(declined.is_none());
    let replacement = review(&f, &["claude", "1", "replace"]).1.unwrap();
    let id = super::config::propose(
        &f.store,
        vec![super::config::instruction("else", "changed")],
    );
    f.store.approve("cli", id, |_| Ok(())).unwrap();
    assert!(f.store.submit("cli", "stale", replacement).is_err());
}

#[test]
fn setup_import_withholds_whole_doubtful_items_without_echoing_input() {
    let f = Fixture::new();
    let write = |path: &str, text: &str| put(f.dir().join(path), text);
    for text in [
        "password = UNSEEN",
        "curl --password UNSEEN",
        "tool --token UNSEEN",
        "tool --api-key UNSEEN",
        "token=174ca26b64a39545ef0820c511922b0e8d37b446",
        "pwd = UNSEEN",
        "Basic UNSEEN",
        "access_key: UNSEEN",
        "UNSEENaGVsbG8=",
        "Bearer\u{00a0}UNSEEN",
        "sk-proj-UNSEENq7jQFi2",
        "ghp_UNSEENk7x5Do",
        "Authorization: Basic UNSEEN",
        r#"{"client_secret": "UNSEEN"}"#,
        "https://example.org/?q=topic&apiKey=UNSEEN",
        "Use @./UNSEEN.md here",
        "UNSEEN4fr8gZxqC1XiWYpS2b",
        "Bearer UNSEEN",
        "-----BEGIN PRIVATE KEY----- UNSEEN",
        "UNSEEN\u{200b}",
        "UNSEENabcdefghijklmnopqrstuvwxyz0123456789",
        "https://UNSEEN@example.org",
        "https://example.org/?token=UNSEEN",
        "${NAME:-UNSEEN}",
        "@UNSEEN",
        "paths: UNSEEN",
    ] {
        write(".claude/CLAUDE.md", text);
        assert!(review(&f, &["claude", "1", "propose"]).1.is_none());
    }
    write(".claude/skills/help/SKILL.md", "Read more");
    write(".claude/skills/help/docs/note.md", "Intro\napi_key=UNSEEN");
    write(
        CODEX,
        "[mcp_servers.x]\nurl='https://example.org'\nbearer_token_env_var='UNSEEN'",
    );
    write(
        ".claude.json",
        r#"{"mcpServers":{"x":{"command":"sh -c UNSEEN"},"y":{"command":"go","args":["--password","UNSEEN"]},"z":{"command":"go","args":["UNSEEN"]},"u":{"url":"https://example.org/UNSEEN?key=UNSEEN"},"w":{"command":"go","custom":"UNSEEN"}}}"#,
    );
    let (shown, result) = review(&f, &["both", "1", "propose"]);
    assert!(result.is_none() && shown.contains("line 2") && shown.contains("argument 1"));
    for input in [
        r#"[{"x":{"command":"UNSEEN"}}]"#,
        r#"{"mcpServers":{"x":{"command":"good","command":"UNSEEN"}}}"#,
        r#"{"mcpServers":{},"mcpServers":{"x":{"command":"UNSEEN"}}}"#,
        r#"{"mcpServers":{"x":{"command":"good","env":{"X":"a","X":"UNSEEN"}}}}"#,
        "{UNSEEN",
    ] {
        write(".claude.json", input);
        write(CODEX, "[]\nUNSEEN");
        let (shown, result) = review(&f, &["both", "1", "propose"]);
        assert!(result.is_none() && shown.matches("malformed").count() == 2);
    }
}

#[test]
fn setup_import_rechecks_even_dropped_values_and_refuses_collisions() {
    let f = Fixture::new();
    let file = f.dir().join(".claude.json");
    put(
        &file,
        r#"{"mcpServers":{"app":{"command":"start","env":{"A":"a"}}}}"#,
    );
    let mut answers = ["claude", "1", "propose"].into_iter();
    let result = review_import(
        &f.dir().canonicalize().unwrap(),
        &f.store.current().unwrap(),
        |_| {
            let answer = answers.next().unwrap();
            if answer == "propose" {
                put(
                    &file,
                    r#"{"mcpServers":{"app":{"command":"start","env":{"A":"b"}}}}"#,
                );
            }
            Ok(answer.to_owned())
        },
    );
    assert!(result.unwrap_err().contains("changed"));
    put(f.dir().join(CODEX), "[mcp_servers.app]\ncommand='other'");
    assert!(review(&f, &["both", "1", "propose"]).1.is_none());
}

#[cfg(unix)]
#[test]
fn setup_import_skips_login_files_links_and_special_files() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let f = Fixture::new();
    for path in [
        ".codex/auth.json",
        ".codex/auth.lock",
        ".claude/.credentials.json",
        ".codex/skills/one/.env",
        ".codex/skills/two/private.pem",
        ".codex/skills/three/auth.json",
    ] {
        let path = f.dir().join(path);
        put(&path, "UNSEEN");
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    }
    for name in ["one", "two", "three", "special", "hard", "soft"] {
        put(
            f.dir().join(format!(".codex/skills/{name}/SKILL.md")),
            "Read this",
        );
    }
    let _socket =
        std::os::unix::net::UnixListener::bind(f.dir().join(".codex/skills/special/s")).unwrap();
    let file = f.dir().join("outside");
    put(&file, "UNSEEN");
    fs::hard_link(&file, f.dir().join(".codex/skills/hard/note")).unwrap();
    symlink(&file, f.dir().join(".codex/skills/soft/note")).unwrap();
    symlink(f.dir(), f.dir().join(".claude/skills")).unwrap();
    symlink(&file, f.dir().join(".codex/AGENTS.override.md")).unwrap();
    put(f.dir().join(".codex/AGENTS.md"), "UNSEEN");
    put(f.dir().join(".claude/CLAUDE.md"), "Safe");
    let (shown, proposal) = review(&f, &["both", "1", "propose"]);
    assert_eq!(proposal.unwrap().changes.len(), 1);
    assert_eq!(
        shown.matches("excluded or questionable Skill path").count(),
        3
    );
    assert_eq!(
        shown
            .matches("link, special file or unreadable path")
            .count(),
        5
    );
    assert!(shown.contains("Safe"));
}

#[test]
fn setup_import_reads_only_complete_skill_roots_and_selected_homes() {
    let f = Fixture::new();
    for path in [
        ".codex/skills/sessions/SKILL.md",
        ".codex/skills/orphan/note.md",
        ".claude/CLAUDE.md",
    ] {
        put(f.dir().join(path), "UNSEEN");
    }
    put(f.dir().join(".codex/AGENTS.override.md"), "  \n");
    put(f.dir().join(".codex/AGENTS.md"), "Fallback");
    put(f.dir().join(".codex/skills/extra/SKILL.md"), "Valid");
    let (shown, result) = review(&f, &["codex", "1", "propose"]);
    assert!(shown.contains("Fallback") && shown.contains("missing SKILL.md"));
    assert_eq!(result.unwrap().changes.len(), 1);
    put(f.dir().join(CODEX), "x".repeat(4 * 1024 * 1024 + 1));
    let (shown, result) = review(&f, &["codex", ""]);
    assert!(shown.contains("limit") && result.is_none());
}

#[test]
fn setup_import_points_out_mentions_above_each_complete_text() {
    let f = Fixture::new();
    let instructions = "Edit liquid/app/lib/src/agent/Shell.\nNever log a password or cookie.\nEmail dev@example.org about @scope/package.\nRead the token from API_KEY=${API_KEY}.";
    let skill = "---\nname: build\n---\nUse the credential store.\nRun the test\u{00a0}suite.\nOpen https://example.org/?q=docs#intro";
    put(f.dir().join(".codex/AGENTS.md"), instructions);
    put(f.dir().join(".codex/skills/build/SKILL.md"), skill);
    put(
        f.dir().join(".codex/skills/build/guide.md"),
        "password: <your-password>\nUse verify_build_configuration_2027 or CheckConfigurationForProjectV2.\nCommit=174ca26b64a39545ef0820c511922b0e8d37b446.\nsha256=01fabc890234567801fabc890234567801fabc890234567801fabc8902345678",
    );
    let (shown, result) = review(&f, &["codex", "1 2", "propose"]);
    assert_eq!(result.unwrap().changes.len(), 2);
    for (lines, text) in [
        ("lines 2, 4", instructions),
        ("line 4", skill),
        ("line 1", "password: <your-password>"),
    ] {
        assert!(shown.contains(&format!("Check {lines} for secrets.\n{text}")));
        assert_eq!(shown.matches(text).count(), 1);
    }
}

#[test]
fn setup_import_rechecks_value_loss_at_submission_and_approval() {
    let f = Fixture::new();
    let id = super::config::propose(
        &f.store,
        vec![super::config::command_server("docs", "before", &["ROOT"])],
    );
    f.store.approve("cli", id, |_| Ok(())).unwrap();
    put(
        f.dir().join(CODEX),
        "[mcp_servers.docs]\ncommand='after'\nenv_vars=['ROOT']",
    );
    let import = |answer| review(&f, &["codex", "1", answer]).1.unwrap();
    let reviewed = import("propose");
    let id = f.store.submit("cli", "import", reviewed.clone()).unwrap();
    f.store
        .remember_key("docs", crate::ValueKind::Env, "ROOT")
        .unwrap();
    assert!(f.store.approve("cli", id, |_| Ok(())).is_err());
    assert!(f.store.submit("cli", "import", reviewed).is_err());
    assert!(
        f.store.current().unwrap().values["docs"]
            .env
            .contains("ROOT")
    );
    let id = f.store.submit("cli", "import", import("replace")).unwrap();
    assert!(
        f.store
            .approve("cli", id, |_| Ok(()))
            .unwrap()
            .values
            .is_empty()
    );
}

#[test]
fn setup_import_accepts_script_lookups_without_defaults() {
    let f = Fixture::new();
    let skill = f.dir().join(".codex/skills/docs");
    put(skill.join("SKILL.md"), "Use the scripts to build docs.");
    put(
        skill.join("run.py"),
        "token = os.getenv('ACCESS_TOKEN')\napi_key = os.environ['DOCS_KEY']",
    );
    put(skill.join("run.js"), "const token = process.env.API_TOKEN;");
    put(skill.join("run.sh"), "tool --token \"$API_TOKEN\"");
    assert!(review(&f, &["codex", "1", "propose"]).1.is_some());
    for line in [
        "token = os.getenv('TOKEN', 'UNSEEN')",
        "const token = process.env.TOKEN || 'UNSEEN';",
    ] {
        put(skill.join("run.py"), line);
        assert!(review(&f, &["codex", "1", "propose"]).1.is_none());
    }
}

#[test]
fn setup_import_explains_how_to_locate_omitted_servers() {
    let f = Fixture::new();
    put(
        f.dir().join(".claude.json"),
        r#"{"mcpServers":{"zebra":{"type":"custom"},"alpha":{"command":"run"}}}"#,
    );
    let (shown, _) = review(&f, &["claude", ""]);
    assert!(shown.contains("server 2 in name order"));
}

#[test]
fn setup_import_reads_a_long_claude_state_with_a_package_at_latest() {
    let f = Fixture::new();
    let history = "x".repeat(3 * 1024 * 1024);
    put(
        f.dir().join(".claude.json"),
        format!(
            r#"{{"projects":"{history}","mcpServers":{{"browser":{{"command":"npx","args":["@example/mcp@latest"]}}}}}}"#
        ),
    );
    let (shown, submission) = review(&f, &["claude", "1", "propose"]);
    assert!(submission.is_some() && !shown.contains("xxxx"));
}
