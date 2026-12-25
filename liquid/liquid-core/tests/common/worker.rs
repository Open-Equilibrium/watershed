use std::path::PathBuf;

use liquid_app_runtime::Confinement;

pub fn worker_program() -> PathBuf {
    let exe = std::env::current_exe().expect("the test executable");
    let program = exe
        .parent()
        .and_then(std::path::Path::parent)
        .expect("the target directory")
        .join("liquid-app-worker");
    assert!(
        program.exists(),
        "build the App worker first: cargo build -p liquid-app-runtime --features worker,unconfined-for-tests"
    );
    program
}

pub fn confinement() -> Confinement {
    if cfg!(target_os = "macos") {
        Confinement::Seatbelt
    } else {
        Confinement::UnconfinedForTests
    }
}
