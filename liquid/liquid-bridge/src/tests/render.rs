use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use liquid_channel::Failure;
use liquid_core::{AppAsset, Error};
use rustix::io::Errno;
use rustix::process::{Pid, test_kill_process};
use serde_json::{Value, json};

use super::app_view::todo_fixture;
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
    folder: &Path,
    workspace: &LiquidWorkspace,
    app: &str,
    script: &str,
    wait: Duration,
    stop: bool,
) -> Result<Value, Failure> {
    let id = folder.join("drawing");
    let _ = fs::remove_file(&id);
    let mut program = Command::new("/bin/sh");
    program.arg("-c").arg(format!("echo $$ > \"$0\"; {script}"));
    program.arg(&id);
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
    let id = fs::read_to_string(&id).unwrap_or_default();
    match id.trim().parse().ok().and_then(Pid::from_raw) {
        Some(id) => assert_eq!(test_kill_process(id), Err(Errno::SRCH)),
        None => assert!(stop, "the second process never ran"),
    }
    drawn
}

#[test]
fn a_picture_comes_from_a_second_process_that_is_ended_with_its_answer_or_its_time() {
    let (folder, workspace, _, app) = todo_fixture("app-render");
    let long = Duration::from_secs(20);
    let drawn = drawn_by(&folder.0, &workspace, &app, DRAWN, long, false).unwrap();
    assert_eq!(
        drawn,
        json!({"picture": "cG5n", "notes": ["right"], "on": "the draft's copy, no real data"})
    );

    for start in ["read -r options", "exec 0<&-"] {
        let refusing = format!(r#"{start}; echo '{{"error":"No element is called “Go”."}}'"#);
        let refused = drawn_by(&folder.0, &workspace, &app, &refusing, long, false).unwrap_err();
        assert_eq!(refused.error, "No element is called “Go”.");
    }

    let gone = drawn_by(&folder.0, &workspace, &app, "exit 1", long, false).unwrap_err();
    assert_eq!(gone.code, "failed");

    let short = Duration::from_secs(1);
    let late = drawn_by(&folder.0, &workspace, &app, "exec sleep 30", short, false).unwrap_err();
    assert!(late.error.contains("within"), "{late:?}");
    let stopped = drawn_by(&folder.0, &workspace, &app, "exec sleep 30", long, true).unwrap_err();
    assert_eq!(stopped.code, "stopped");
}

#[test]
fn an_agent_of_this_computer_draws_before_a_linked_one_that_waited_longer() {
    let (turns, went, life) = (Turns::default(), Mutex::new(Vec::new()), Life::new());
    let soon = Instant::now() + Duration::from_secs(20);
    let first = turns.take(true, soon, &life).unwrap();
    std::thread::scope(|scope| {
        for linked in [true, false] {
            let (turns, went, life) = (&turns, &went, &life);
            scope.spawn(move || {
                let _turn = turns.take(linked, soon, life).unwrap();
                went.lock().unwrap().push(linked);
            });
            std::thread::sleep(Duration::from_millis(200));
        }
        drop(first);
    });
    assert_eq!(went.into_inner().unwrap(), [false, true]);
}
