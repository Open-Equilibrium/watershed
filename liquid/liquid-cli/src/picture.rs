use std::fs::{self, File, Metadata};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD};
use liquid_channel::{Failure, MAX_RENDER_FILE_BYTES, MAX_RENDER_FILES, Response};
use serde_json::{Value, json};

use crate::protocol::{copied, failed, usage};

const LIMIT: (&str, usize) = ("MAX_RENDER_FILE_BYTES", MAX_RENDER_FILE_BYTES as usize);

pub(super) struct Given {
    disk: PathBuf,
    file: File,
    pub(super) bytes: u64,
}

#[cfg(unix)]
fn plain(disk: &Path) -> io::Result<Option<(File, Metadata)>> {
    use std::os::unix::fs::MetadataExt;

    let seen = disk.symlink_metadata()?;
    if !seen.is_file() {
        return Ok(None);
    }
    let file = File::open(disk)?;
    let meta = file.metadata()?;
    let same = (meta.dev(), meta.ino()) == (seen.dev(), seen.ino());
    Ok(same.then_some((file, meta)))
}

#[cfg(windows)]
fn plain(disk: &Path) -> io::Result<Option<(File, Metadata)>> {
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    if !disk.symlink_metadata()?.is_file() {
        return Ok(None);
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(disk)?;
    let meta = file.metadata()?;
    Ok(meta.is_file().then_some((file, meta)))
}

pub(super) fn opened(
    path: &str,
    (name, most): (&str, usize),
    command: &str,
) -> Result<Given, Failure> {
    let disk = PathBuf::from(path);
    let wrong = |error| usage(&format!("{path}: {error}"));
    let (file, meta) = plain(&disk)
        .map_err(wrong)?
        .ok_or_else(|| usage(&format!("{path} is not a plain file")))?;
    let bytes = meta.len();
    if bytes > most as u64 {
        let text = format!("{path} is over {most} bytes, the most an App takes ({name}).");
        return Err(Failure::limit("limit", text, most, Some(command)));
    }
    Ok(Given { disk, file, bytes })
}

fn over(text: String, limit: usize) -> Failure {
    Failure::limit("limit", text, limit, Some("app render"))
}

pub(super) fn given(args: &mut Value) -> Result<Vec<Given>, Failure> {
    let mut files = Vec::new();
    for step in args["do"].as_array_mut().into_iter().flatten() {
        let Some(asked) = step.as_str().filter(|step| step.starts_with("file:")) else {
            continue;
        };
        let (label, paths) = asked
            .split_once('>')
            .ok_or_else(|| usage(&format!("Write file:Label>path, not {asked}")))?;
        let mut named = label.to_owned();
        for path in paths.split('>') {
            if files.len() == MAX_RENDER_FILES {
                let most = format!(
                    "One picture takes at most {MAX_RENDER_FILES} files (MAX_RENDER_FILES)."
                );
                return Err(over(most, MAX_RENDER_FILES));
            }
            files.push(opened(path, LIMIT, "app render")?);
            let name = Path::new(path).file_name().unwrap_or_default();
            named.push('>');
            named.push_str(&name.to_string_lossy());
        }
        *step = json!(named);
    }
    if !files.is_empty() {
        args["files"] = files.iter().map(|given| given.bytes).collect();
    }
    Ok(files)
}

pub(super) fn send(writer: &mut impl Write, files: Vec<Given>) -> Result<(), Failure> {
    for Given { disk, file, bytes } in files {
        copied(writer, file, &disk, bytes)?;
    }
    writer.flush().map_err(failed)
}

pub(super) fn has_folder(file: &Path) -> bool {
    let folder = file.parent().unwrap_or(Path::new(""));
    folder.as_os_str().is_empty() || folder.is_dir()
}

pub(super) fn target(args: &mut Value) -> Result<PathBuf, Failure> {
    let file = args["file"].as_str().map(PathBuf::from).unwrap_or_default();
    if let Some(args) = args.as_object_mut() {
        args.remove("file");
    }
    let png = file.extension().is_some_and(|end| end == "png");
    if !png || !has_folder(&file) {
        let wanted = "app render takes a .png file in a folder that exists";
        return Err(usage(wanted));
    }
    Ok(file)
}

pub(super) fn keep(mut response: Response, file: &Path) -> Result<Response, Failure> {
    if !response.ok {
        return Ok(response);
    }
    let result = response.result.as_mut().and_then(Value::as_object_mut);
    let result = result.ok_or_else(|| failed("Liquid sent no picture."))?;
    let picture = result.remove("picture");
    let picture = picture.as_ref().and_then(Value::as_str);
    let bytes = STANDARD
        .decode(picture.ok_or_else(|| failed("Liquid sent no picture."))?)
        .map_err(failed)?;
    placed(file, &bytes)?;
    result.insert("file".into(), json!(file));
    Ok(response)
}

pub(super) fn placed(file: &Path, bytes: &[u8]) -> Result<(), Failure> {
    let wrong = |error| failed(format!("{}: {error}", file.display()));
    let (part, mut open) = beside(file).map_err(wrong)?;
    let kept = open.write_all(bytes).and_then(|()| fs::rename(&part, file));
    kept.map_err(|error| {
        let _ = fs::remove_file(&part);
        wrong(error)
    })
}

fn beside(file: &Path) -> io::Result<(PathBuf, File)> {
    let mut turn = 0;
    loop {
        let part = file.with_extension(format!("{}.{turn}.part", std::process::id()));
        match File::create_new(&part) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && turn < 100 => turn += 1,
            made => return made.map(|made| (part, made)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(text: &str) -> Response {
        serde_json::from_str(text).expect("a response")
    }

    #[test]
    fn a_picture_replaces_only_its_own_file_and_needs_its_bytes() {
        let folder = std::env::temp_dir().join(format!("liq-picture-{}", std::process::id()));
        fs::create_dir(&folder).expect("a new folder");
        let file = folder.join("a.png");
        let other = folder.join(format!("a.{}.0.part", std::process::id()));
        fs::write(&other, "mine").expect("a file");
        fs::write(&file, "old").expect("a file");
        for empty in [
            r#"{"ok":true}"#,
            r#"{"ok":true,"result":[]}"#,
            r#"{"ok":true,"result":{}}"#,
        ] {
            assert!(keep(response(empty), &file).is_err(), "{empty}");
        }
        let refused = r#"{"ok":false,"error":{"code":"busy","error":"b"}}"#;
        assert!(keep(response(refused), &file).is_ok_and(|kept| !kept.ok));
        assert_eq!(fs::read(&file).ok(), Some(b"old".to_vec()));
        keep(
            response(r#"{"ok":true,"result":{"picture":"cG5n"}}"#),
            &file,
        )
        .expect("kept");
        assert_eq!(fs::read(&file).ok(), Some(b"png".to_vec()));
        assert_eq!(fs::read(&other).ok(), Some(b"mine".to_vec()));
        assert_eq!(fs::read_dir(&folder).map(Iterator::count).ok(), Some(2));
        fs::remove_dir_all(&folder).expect("removed");
    }
}
