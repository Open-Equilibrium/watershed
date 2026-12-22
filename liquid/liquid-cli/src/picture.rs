use std::fs;
use std::path::{Path, PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD};
use liquid_channel::{Failure, Response};
use serde_json::{Value, json};

use crate::protocol::{failed, usage};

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
