#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used)]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Instant;

use liquid_core::{Ask, Example, Question};
#[cfg(engine)]
use liquid_model_runtime::HelperFailure;
use liquid_model_runtime::{Confinement, Helper};

fn program() -> PathBuf {
    let test = std::env::current_exe().unwrap();
    liquid_model_runtime::worker_program(&test).unwrap()
}

fn text(field: &str, value: &str) -> (String, String) {
    (field.into(), value.into())
}

fn ask() -> Ask {
    let question = |field: &str, options: &[&str]| Question {
        field: field.into(),
        options: options.iter().map(|option| (*option).into()).collect(),
    };
    Ask {
        instruction: "High when someone cannot work or loses money, Medium when there is a way around it, Low for everything else.".into(),
        row: vec![text("Title", "Export hangs"), text("Message", "Nobody in our office can export since this morning, we cannot send invoices.")],
        examples: vec![Example { row: vec![text("Title", "Dark mode"), text("Message", "It would be nice to have a dark mode.")], answers: vec![2, 3] }],
        questions: vec![question("Priority", &["High", "Medium", "Low"]), question("Category", &["Bug", "Billing", "Question", "Idea"])],
    }
}

fn held(id: u32) -> Vec<String> {
    let mut list = std::process::Command::new("/usr/sbin/lsof");
    list.args(["-w", "-a", "-p", &id.to_string(), "-d", "0-9999", "-F", "f"]);
    let list = String::from_utf8(list.output().unwrap().stdout).unwrap();
    let files = list.lines().filter_map(|line| line.strip_prefix('f'));
    files.map(str::to_owned).collect()
}

#[cfg(engine)]
#[test]
fn a_file_that_is_no_model_is_refused_inside_seatbelt() {
    let program = Path::new(env!("CARGO_BIN_EXE_liquid-model-worker"));
    let file = File::open(program).unwrap();
    let helper = Helper::start(program, Confinement::Seatbelt, file).unwrap();
    let refused = helper.ready().unwrap_err();
    let not_loaded = HelperFailure::Stopped("the model file could not be loaded".into());
    assert!(
        [not_loaded, HelperFailure::NoGraphics].contains(&refused),
        "{refused:?}"
    );
}

#[test]
#[ignore = "needs the real model: LIQUID_TEST_MODEL names the file"]
fn the_real_model_decides_inside_seatbelt() {
    let file = std::env::var_os("LIQUID_TEST_MODEL").unwrap();
    for start in 0..2 {
        let began = Instant::now();
        let file = File::open(Path::new(&file)).unwrap();
        let helper = Helper::start(&program(), Confinement::Seatbelt, file).unwrap();
        helper.ready().unwrap();
        assert_eq!(held(helper.id()), ["0", "1", "2"]);
        println!("start {start}: ready after {:?}", began.elapsed());
        for _ in 0..3 {
            let began = Instant::now();
            let answers = helper.decide(&ask()).unwrap();
            println!("{:?} {answers:?}", began.elapsed());
            assert!(answers[0].percents[0] > 60, "{answers:?}");
            assert!(answers[1].percents[0] > 60, "{answers:?}");
        }
    }
}
