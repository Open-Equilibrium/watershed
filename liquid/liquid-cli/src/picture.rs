use std::fs::{self, File};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD};
use liquid_channel::{Failure, MAX_RENDER_FILE_BYTES, MAX_RENDER_FILES, Response};
use serde_json::{Value, json};

use crate::protocol::{copied, failed, usage};

pub(super) struct Given {
    disk: PathBuf,
    file: File,
    bytes: u64,
}

fn opened(path: &str) -> Result<Given, Failure> {
    let disk = PathBuf::from(path);
    let wrong = |error| usage(&format!("{path}: {error}"));
    let seen = disk.symlink_metadata().map_err(wrong)?;
    let plain = || usage(&format!("{path} is not a plain file"));
    if !seen.is_file() {
        return Err(plain());
    }
    let file = File::open(&disk).map_err(wrong)?;
    let meta = file.metadata().map_err(wrong)?;
    if (meta.dev(), meta.ino()) != (seen.dev(), seen.ino()) {
        return Err(plain());
    }
    let bytes = meta.len();
    if bytes > MAX_RENDER_FILE_BYTES {
        let most = format!(
            "{path} is over {MAX_RENDER_FILE_BYTES} bytes, the most an App takes (MAX_RENDER_FILE_BYTES)."
        );
        return Err(over(most, MAX_RENDER_FILE_BYTES as usize));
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
            files.push(opened(path)?);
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

pub(super) fn send(stream: &UnixStream, files: Vec<Given>) -> Result<(), Failure> {
    for Given { disk, file, bytes } in files {
        copied(stream, file, &disk, bytes)?;
    }
    Ok(())
}

pub(super) fn target(args: &mut Value) -> Result<PathBuf, Failure> {
    let file = args["file"].as_str().map(PathBuf::from).unwrap_or_default();
    if let Some(args) = args.as_object_mut() {
        args.remove("file");
    }
    let png = file.extension().is_some_and(|end| end == "png");
    let folder = file.parent().unwrap_or(Path::new(""));
    if !png || !(folder.as_os_str().is_empty() || folder.is_dir()) {
        let wanted = "app render takes a .png file in a folder that exists";
        return Err(usage(wanted));
    }
    Ok(file)
}

pub(super) fn keep(mut response: Response, file: &Path) -> Result<Response, Failure> {
    let Some(Value::Object(result)) = &mut response.result else {
        return Ok(response);
    };
    let picture = result.remove("picture");
    let picture = picture.as_ref().and_then(Value::as_str);
    let bytes = STANDARD
        .decode(picture.ok_or_else(|| failed("Liquid sent no picture."))?)
        .map_err(failed)?;
    let part = file.with_extension(format!("{}.part", std::process::id()));
    let kept = fs::write(&part, bytes).and_then(|()| fs::rename(&part, file));
    kept.map_err(|error| {
        let _ = fs::remove_file(&part);
        failed(format!("{}: {error}", file.display()))
    })?;
    result.insert("file".into(), json!(file));
    Ok(response)
}
