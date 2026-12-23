use std::io::BufReader;
use std::path::{Path, PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD};
use liquid_channel::{Failure, MAX_FONT_BYTES, MAX_PICTURE_BYTES, Request, Response, is_font};
use serde_json::{Value, json};

use crate::picture::{Given, has_folder, opened, placed};
use crate::protocol::{failed, read_response, send, usage};

pub(super) fn given(args: &mut Value) -> Result<Given, Failure> {
    let path = args["path"].as_str().unwrap_or_default().to_owned();
    let file = args.as_object_mut().and_then(|args| args.remove("file"));
    let Some(Value::String(file)) = file else {
        let wanted = format!("{path} is a picture or font: name it with --file <file>");
        return Err(usage(&wanted));
    };
    let limit = match is_font(&path) {
        true => ("MAX_FONT_BYTES", MAX_FONT_BYTES),
        false => ("MAX_PICTURE_BYTES", MAX_PICTURE_BYTES),
    };
    let given = opened(&file, limit, "app draft write")?;
    args["size"] = json!(given.bytes);
    Ok(given)
}

pub(super) fn target(args: &mut Value) -> Result<Option<PathBuf>, Failure> {
    let Some(asked) = args["save"].as_str() else {
        return Ok(None);
    };
    let parts = asked.split_once('=');
    let parts = parts.filter(|(path, file)| !path.is_empty() && !file.is_empty());
    let (path, file) = parts.ok_or_else(|| usage("--save takes <path>=<file>"))?;
    let (path, file) = (path.to_owned(), PathBuf::from(file));
    if !has_folder(&file) {
        return Err(usage("--save takes a file in a folder that exists"));
    }
    args["save"] = json!(path);
    Ok(Some(file))
}

pub(super) fn save(socket: &Path, request: &Request, file: &Path) -> Result<Response, Failure> {
    let mut bytes = Vec::new();
    let mut first = None;
    for part in 0.. {
        let mut asked = request.clone();
        asked.args["part"] = json!(part);
        let stream = send(socket, asked)?;
        let mut response = read_response(&mut BufReader::new(&stream))?;
        if !response.ok {
            return Ok(response);
        }
        let told = response.result.as_mut().and_then(Value::as_object_mut);
        let told = told.ok_or_else(|| failed("Liquid sent no file."))?;
        let sent = told.remove("bytes");
        let sent = sent.as_ref().and_then(Value::as_str).unwrap_or_default();
        let sent = STANDARD.decode(sent).map_err(failed)?;
        let size = told.get("size").and_then(Value::as_u64).unwrap_or(0);
        if *first.get_or_insert_with(|| told.clone()) != *told {
            return Err(failed("The file changed while it was read. Try again."));
        }
        let most = MAX_PICTURE_BYTES.max(MAX_FONT_BYTES) as u64;
        bytes.extend(sent);
        let held = bytes.len() as u64;
        if size > most || held > size || (held < size && held <= part) {
            return Err(failed("Liquid sent a file that does not fit its size."));
        }
        if held == size {
            placed(file, &bytes)?;
            told.insert("file".into(), json!(file));
            return Ok(response);
        }
    }
    Err(failed("Liquid sent no file."))
}
