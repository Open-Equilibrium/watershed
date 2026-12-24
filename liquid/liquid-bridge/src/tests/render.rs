use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use liquid_channel::Failure;
use liquid_core::{AppAsset, Error};
use serde_json::{Value, json};

use super::app_view::todo_fixture;
use super::t3::until;
use crate::api::replica::LiquidWorkspace;
use crate::life::Life;
use crate::render::picture;
use crate::turns::Turns;

const DRAWN: &str = r#"
read -r options; read -r first; read -r second; read -r tree
echo 'flutter: a word of the engine'
echo '[2,null]'
read -r after || exit 1
said=right
case "$options" in *'"width":340'*) ;; *) said=options;; esac
case "$first$second" in *'"file"'*'"YSxi"'*'"file"'*'"Yw=="'*) ;; *) said=files;; esac
case "$tree" in *'"kind":"tree"'*Add*) ;; *) said=tree;; esac
case "$after" in *'"kind":"tree"'*) ;; *) said=after;; esac
printf '{"picture":"cG5n","notes":["%s"]}\n' "$said"
exec sleep 30
"#;

fn drawn_by(
    workspace: &LiquidWorkspace,
    app: &str,
    script: &str,
    wait: Duration,
    stop: bool,
) -> Result<Value, Failure> {
    let id = std::env::temp_dir().join(format!("app-render-{}", std::process::id()));
    let mut program = Command::new("/bin/sh");
    let script = format!("echo $$ > '{}'\n{script}", id.display());
    program.args(["-c", &script]);
    let mut render = {
        let mut inner = workspace.state().unwrap();
        let owner = inner.owner();
        inner.workspace.app_render(&owner, app)?
    };
    let options = json!({"width": 340, "do": ["x".repeat(100_000)]});
    let read = Box::new(|_: &AppAsset| Err(Error::NotFound));
    render.give(vec![b"a,b".to_vec(), b"c".to_vec()]);
    let life = Life::new();
    if stop {
        life.end();
    }
    let drawn = picture(render, read, &options, program, wait, &life);
    if let Ok(process) = std::fs::read_to_string(&id) {
        std::fs::remove_file(&id).unwrap();
        let mut check = Command::new("/bin/kill");
        let left = check.args(["-0", process.trim()]).output().unwrap();
        assert!(!left.status.success(), "{process} still runs");
    } else {
        assert!(stop, "the second process never started");
    }
    drawn
}

#[test]
fn a_picture_comes_from_a_second_process_that_is_ended_with_its_answer_or_its_time() {
    let (_folder, workspace, _, app) = todo_fixture("app-render");
    let start = Instant::now();
    let long = Duration::from_secs(20);
    let drawn = drawn_by(&workspace, &app, DRAWN, long, false).unwrap();
    assert_eq!(
        drawn,
        json!({"picture": "cG5n", "notes": ["right"], "on": "the draft's copy, no real data"})
    );

    for start in ["read -r options", "exec 0<&-"] {
        let refusing = format!(r#"{start}; echo '{{"error":"No element is called “Go”."}}'"#);
        let refused = drawn_by(&workspace, &app, &refusing, long, false).unwrap_err();
        assert_eq!(refused.error, "No element is called “Go”.");
    }

    let gone = drawn_by(&workspace, &app, "exit 1", long, false).unwrap_err();
    assert_eq!(gone.code, "failed");

    let short = Duration::from_secs(1);
    let late = drawn_by(&workspace, &app, "exec sleep 30", short, false).unwrap_err();
    assert!(late.error.contains("within 1 seconds"), "{late:?}");
    let stopped = drawn_by(&workspace, &app, "exec sleep 30", long, true).unwrap_err();
    assert_eq!(stopped.code, "stopped");
    assert!(start.elapsed() < long, "{:?}", start.elapsed());
}

#[test]
fn drawing_goes_in_turn_and_an_agent_of_this_computer_goes_first() {
    let (turns, went) = (Turns::default(), Mutex::new(Vec::new()));
    let life = Life::new();
    let soon = Instant::now() + Duration::from_secs(20);
    let first = turns.take(true, soon, &life).unwrap();
    std::thread::scope(|scope| {
        let callers = [Some("host a"), Some("host b"), Some("host a"), None];
        for (at, link) in callers.into_iter().enumerate() {
            let (turns, went, life) = (&turns, &went, &life);
            scope.spawn(move || {
                let _turn = turns.take(link.is_some(), soon, life).unwrap();
                went.lock().unwrap().push(link);
            });
            until(|| turns.waiting() == at + 1);
        }
        let ended = Life::new();
        ended.end();
        let refused = turns.take(false, soon, &ended).err().unwrap();
        assert_eq!(refused.code, "stopped");
        let late = turns.take(false, Instant::now(), &life).err().unwrap();
        assert_eq!(late.code, "busy");
        drop(first);
    });
    let went = went.into_inner().unwrap();
    let expected = [None, Some("host a"), Some("host b"), Some("host a")];
    assert_eq!(went, expected);
    drop(turns.take(false, soon, &life).unwrap());
}
