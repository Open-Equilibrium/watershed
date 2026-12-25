use std::path::{Path, PathBuf};

use liquid_channel::{Failure, MAX_TABLE_FILE_BYTES, Response};
use serde_json::{Value, json};

use crate::picture::{Given, has_folder, opened, placed};
use crate::protocol::{failed, usage};

const LIMIT: (&str, usize) = ("MAX_TABLE_FILE_BYTES", MAX_TABLE_FILE_BYTES);

pub(super) fn given(args: &mut Value) -> Result<Vec<Given>, Failure> {
    let paths = args["paths"].take();
    let mut files = Vec::new();
    let mut named = Vec::new();
    for path in paths.as_array().into_iter().flatten() {
        let path = path.as_str().unwrap_or_default();
        let file = opened(path, LIMIT, "table import")?;
        let name = Path::new(path).file_name().unwrap_or_default();
        named.push(json!({"name": name.to_string_lossy(), "bytes": file.bytes}));
        files.push(file);
    }
    if files.is_empty() {
        return Err(usage("table import takes at least one .csv file"));
    }
    args["files"] = json!(named);
    Ok(files)
}

pub(super) fn target(args: &mut Value) -> Result<PathBuf, Failure> {
    let file = args["file"].take();
    let file = PathBuf::from(file.as_str().unwrap_or_default());
    let csv = file
        .extension()
        .is_some_and(|end| end.eq_ignore_ascii_case("csv"));
    if !csv || !has_folder(&file) {
        let wanted = "table export takes a .csv file in a folder that exists";
        return Err(usage(wanted));
    }
    Ok(file)
}

pub(super) fn keep(mut response: Response, file: &Path) -> Result<Response, Failure> {
    if !response.ok {
        return Ok(response);
    }
    let told = response.result.as_mut().and_then(Value::as_object_mut);
    let told = told.ok_or_else(|| failed("Liquid sent no Table."))?;
    let Some(Value::String(text)) = told.remove("text") else {
        return Err(failed("Liquid sent no Table."));
    };
    placed(file, text.as_bytes())?;
    told.insert("file".into(), json!(file));
    Ok(response)
}
