use super::*;
use std::io::Write;

fn folder(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("plain-files-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir(&folder).unwrap();
    folder
}

#[test]
fn a_write_that_fails_keeps_the_last_file_and_leaves_nothing_beside_it() {
    let folder = folder("fails");
    let path = folder.join("kept.json");
    replace(&path, true, |_, file| file.write_all(b"first")).unwrap();
    replace(&path, true, |_, file| {
        file.write_all(b"half")?;
        Err(Error::other("the source ended"))
    })
    .unwrap_err();
    assert_eq!(std::fs::read(&path).unwrap(), b"first");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    assert_eq!(capped(File::open(&path).unwrap(), 4).unwrap(), None);
    let whole = capped(File::open(&path).unwrap(), 5).unwrap();
    assert_eq!(whole.as_deref(), Some(b"first".as_slice()));
    std::fs::remove_dir_all(folder).unwrap();
}

#[cfg(unix)]
#[test]
fn a_folder_and_a_pipe_are_no_plain_files_and_a_link_is_followed_only_when_asked() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let folder = folder("kinds");
    let (path, link, pipe) = (folder.join("a"), folder.join("link"), folder.join("pipe"));
    replace(&path, true, |_, file| file.write_all(b"a")).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    symlink(&path, &link).unwrap();
    assert!(read(&link, Link::Follow).unwrap().is_some());
    assert!(read(&link, Link::Refuse).is_err());
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    for other in [&folder, &pipe] {
        assert!(read(other, Link::Follow).unwrap().is_none());
    }
    std::fs::remove_dir_all(folder).unwrap();
}
