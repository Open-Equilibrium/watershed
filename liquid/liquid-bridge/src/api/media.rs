use std::fs::File;
use std::io::{Read, Write};

use liquid_core::{AttachmentId, PART, Upload};

use super::replica::LiquidWorkspace;
use crate::frb_generated::StreamSink;
use crate::given::stored;
use crate::keys::random_hex;
use crate::message::message;
use crate::mirror::Mirror;
use crate::state::Door;

pub const MAX_SHOWN: i64 = 100 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMedia {
    pub name: String,
    pub media_type: String,
    pub attachment: String,
    pub size: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeUpload {
    pub written: i64,
    pub size: i64,
    pub attachment: Option<String>,
}

impl Door {
    pub(crate) fn upload_with(
        &self,
        label: &str,
        size: u64,
        source: &mut dyn Read,
        mut deliver: impl FnMut(BridgeUpload) -> bool,
    ) -> Result<(), String> {
        let failed = |error: std::io::Error| format!("{label}: {error}");
        let mut upload = self.open()?.begin(size)?;
        let mut buffer = vec![0; PART];
        loop {
            let read = match fill(source, &mut buffer) {
                Ok(read) => read,
                Err(error) => return Err(self.discard(upload, failed(error))),
            };
            if read == 0 {
                break;
            }
            let part = &buffer[..read];
            let written = self
                .open()
                .and_then(|open| open.ask(|workspace| workspace.upload(&mut upload, part)))
                .map(|()| upload.written());
            let written = match written {
                Ok(written) => written,
                Err(error) => return Err(self.discard(upload, error)),
            };
            let progress = BridgeUpload {
                written: written.mirror(),
                size: size.mirror(),
                attachment: None,
            };
            if !deliver(progress) {
                let _ = self.discard(upload, String::new());
                return Ok(());
            }
        }
        let finished = self
            .open()?
            .ask(|workspace| workspace.finish_upload(upload))?;
        deliver(BridgeUpload {
            written: finished.size.mirror(),
            size: finished.size.mirror(),
            attachment: Some(finished.id.mirror()),
        });
        Ok(())
    }

    fn discard(&self, upload: Upload, error: String) -> String {
        match self.open() {
            Ok(workspace) => workspace.discard(upload, error),
            Err(_) => error,
        }
    }
}

impl LiquidWorkspace {
    pub fn add_file(&self, path: String, sink: StreamSink<BridgeUpload>) -> Result<(), String> {
        let refused = sink.clone();
        if let Err(error) = self.add_file_with(path, |upload| sink.add(upload).is_ok()) {
            let _ = refused.add_error(error);
        }
        Ok(())
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn add_file_with(
        &self,
        path: String,
        deliver: impl FnMut(BridgeUpload) -> bool,
    ) -> Result<(), String> {
        let failed = |error: std::io::Error| format!("{path}: {error}");
        let mut file = File::open(&path).map_err(failed)?;
        let size = file.metadata().map_err(failed)?.len();
        self.door().upload_with(&path, size, &mut file, deliver)
    }

    pub fn add_bytes(&self, bytes: Vec<u8>) -> Result<String, String> {
        let mut upload = self.begin(bytes.len() as u64)?;
        for part in bytes.chunks(PART) {
            if let Err(error) = self.ask(|workspace| workspace.upload(&mut upload, part)) {
                return Err(self.discard(upload, error));
            }
        }
        let finished = self.ask(|workspace| workspace.finish_upload(upload))?;
        Ok(finished.id.mirror())
    }

    pub fn read_attachment(&self, attachment: String) -> Result<Vec<u8>, String> {
        let id = stored(&attachment)?;
        let size = self.size(&id)?;
        if size > MAX_SHOWN as u64 {
            return Err("too large to show".into());
        }
        let mut bytes = Vec::with_capacity(size as usize);
        self.each_part(&id, |part| {
            bytes.extend_from_slice(&part);
            Ok(())
        })?;
        Ok(bytes)
    }

    pub fn read_attachment_range(
        &self,
        attachment: String,
        start: i64,
        length: i64,
    ) -> Result<Vec<u8>, String> {
        let id = stored(&attachment)?;
        let size = self.size(&id)?;
        let start = u64::try_from(start).map_err(|_| "the range starts before the file")?;
        let length = u64::try_from(length).map_err(|_| "the range has a negative length")?;
        if length > PART as u64 {
            return Err("the range is longer than a part".into());
        }
        let end = start
            .checked_add(length)
            .filter(|end| *end <= size)
            .ok_or("the range is past the end of the file")?;
        let part = PART as u64;
        let mut bytes = Vec::with_capacity(length as usize);
        if length == 0 {
            return Ok(bytes);
        }
        for index in start / part..=(end - 1) / part {
            let from = start.max(index * part);
            let to = end.min((index + 1) * part);
            let stored = self
                .ask(|workspace| workspace.attachment_part(&id, index))?
                .ok_or("the file changed while it was read")?;
            let within = stored
                .get((from - index * part) as usize..(to - index * part) as usize)
                .ok_or("the file changed while it was read")?;
            bytes.extend_from_slice(within);
        }
        Ok(bytes)
    }

    pub fn save_attachment(&self, attachment: String, path: String) -> Result<(), String> {
        let id = stored(&attachment)?;
        self.size(&id)?;
        let failed = |error: std::io::Error| format!("{path}: {error}");
        let target = std::path::Path::new(&path);
        let partial = target.with_file_name(format!(".liquid-saving-{}", random_hex()?));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)
            .map_err(failed)?;
        let written = self
            .each_part(&id, |part| file.write_all(&part).map_err(failed))
            .and_then(|()| file.sync_all().map_err(failed));
        drop(file);
        let renamed = written.and_then(|()| std::fs::rename(&partial, target).map_err(failed));
        if renamed.is_err() {
            let _ = std::fs::remove_file(&partial);
        }
        renamed
    }

    fn begin(&self, size: u64) -> Result<Upload, String> {
        let mut inner = self.state()?;
        let owner = inner.owner();
        inner.workspace.begin_upload(&owner, size).map_err(message)
    }

    fn discard(&self, upload: Upload, error: String) -> String {
        if let Ok(mut inner) = self.state() {
            let _ = inner.workspace.discard_upload(upload);
        }
        error
    }

    fn size(&self, id: &AttachmentId) -> Result<u64, String> {
        self.state()?
            .workspace
            .attachment_size(id)
            .map_err(message)?
            .ok_or_else(|| "not found".to_string())
    }

    #[flutter_rust_bridge::frb(ignore)]
    pub(crate) fn each_part(
        &self,
        id: &AttachmentId,
        mut take: impl FnMut(Vec<u8>) -> Result<(), String>,
    ) -> Result<(), String> {
        let size = self.size(id)?;
        let mut index = 0;
        let mut total = 0;
        loop {
            let part = self.ask(|workspace| workspace.attachment_part(id, index))?;
            let Some(part) = part else {
                break;
            };
            total += part.len() as u64;
            take(part)?;
            index += 1;
        }
        if total != size {
            return Err("the file changed while it was read".into());
        }
        Ok(())
    }
}

fn fill(source: &mut dyn Read, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut read = 0;
    while read < buffer.len() {
        match source.read(&mut buffer[read..]) {
            Ok(0) => break,
            Ok(more) => read += more,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(read)
}
