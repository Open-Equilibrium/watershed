use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;

use liquid_channel::{MAX_REQUEST_BYTES, Response};

use super::workspace::{Folder, Memory};
use crate::api::replica::LiquidWorkspace;

fn short(name: &str) -> Folder {
    let dir = std::path::PathBuf::from("/tmp").join(format!("lqb-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Folder(dir)
}

fn no_runtime() -> Result<liquid_core::AppRuntime, liquid_core::Error> {
    Err(liquid_core::Error::App(
        "no App runtime in this test".into(),
    ))
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn ask(path: &Path, line: &[u8]) -> Response {
    let mut stream = UnixStream::connect(path).unwrap();
    let _ = stream.write_all(line);
    let _ = stream.write_all(b"\n");
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).unwrap();
    serde_json::from_str(&answer).unwrap()
}

#[test]
fn the_channel_is_owner_only_and_closing_the_workspace_removes_it() {
    let folder = short("permissions");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), no_runtime)
            .unwrap();
    workspace.serve(&path).unwrap();
    assert_eq!(mode(path.parent().unwrap()), 0o700);
    assert_eq!(mode(&path), 0o600);
    drop(workspace);
    assert!(!path.exists());
}

#[test]
fn an_oversize_request_is_refused_naming_the_cap() {
    let folder = short("oversize");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), no_runtime)
            .unwrap();
    workspace.serve(&path).unwrap();
    let refused = ask(&path, &vec![b'x'; MAX_REQUEST_BYTES + 1]);
    assert!(!refused.ok);
    let error = refused.error.unwrap();
    assert_eq!(error.code, "too_large");
    assert_eq!(error.limit, Some(MAX_REQUEST_BYTES as u64));
}

#[test]
fn a_thread_the_app_never_started_is_refused_over_the_channel() {
    let folder = short("unknown");
    let path = liquid_channel::socket_path_in(&folder.0);
    let mut workspace =
        LiquidWorkspace::open_at(&folder.0.join("replica"), &Memory::default(), no_runtime)
            .unwrap();
    workspace.serve(&path).unwrap();
    let refused = ask(
        &path,
        br#"{"thread":"ghost","command":"status","args":null}"#,
    );
    assert_eq!(refused.error.unwrap().code, "unknown_thread");
}
