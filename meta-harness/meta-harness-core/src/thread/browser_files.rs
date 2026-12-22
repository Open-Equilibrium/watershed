use serde::{Deserialize, Serialize};

use super::Thread;
use super::files::{FileAsset, base64_bytes};

pub const MAX_BROWSER_FILE_BYTES: usize = 100 * 1024 * 1024;
pub const MAX_BROWSER_FILES: usize = 20;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BrowserDownload {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct BrowserFile {
    pub name: String,
    pub mime_type: String,
    #[serde(with = "base64_bytes")]
    pub bytes: Vec<u8>,
}

pub(crate) struct Form {
    pub content_type: String,
    pub body: Vec<u8>,
}

fn quoted(name: &str) -> String {
    name.replace('"', "%22")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

fn form(files: &[BrowserFile]) -> Result<Form, String> {
    if files.len() > MAX_BROWSER_FILES {
        return Err(format!("A page takes at most {MAX_BROWSER_FILES} files."));
    }
    let total: usize = files.iter().map(|file| file.bytes.len()).sum();
    if total > MAX_BROWSER_FILE_BYTES {
        return Err(format!(
            "The files are larger than {} MB together.",
            MAX_BROWSER_FILE_BYTES / (1024 * 1024)
        ));
    }
    let boundary = crate::t3::fresh_id("liquid");
    let mut body = Vec::with_capacity(total + 512 * (files.len() + 1));
    for file in files {
        let kind = Some(file.mime_type.as_str())
            .filter(|kind| !kind.is_empty() && !kind.contains(char::is_control))
            .unwrap_or("application/octet-stream");
        body.extend_from_slice(
            format!(
                "--{boundary}\r\ncontent-disposition: form-data; name=\"file\"; \
                 filename=\"{}\"\r\ncontent-type: {kind}\r\n\r\n",
                quoted(&file.name)
            )
            .as_bytes(),
        );
        body.extend_from_slice(&file.bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok(Form {
        content_type: format!("multipart/form-data; boundary={boundary}"),
        body,
    })
}

impl Thread {
    pub(crate) async fn browser_download(&self, tab: &str, id: &str) -> Result<FileAsset, String> {
        let fetched = self
            .client
            .http
            .browser_download(&self.id, tab, id, MAX_BROWSER_FILE_BYTES)
            .await?;
        Ok(FileAsset {
            mime_type: fetched.mime_type,
            bytes: fetched.bytes,
        })
    }

    pub(crate) async fn browser_upload(
        &self,
        tab: &str,
        chooser: &str,
        files: &[BrowserFile],
    ) -> Result<(), String> {
        let form = form(files)?;
        self.client
            .http
            .browser_upload(&self.id, tab, chooser, &form)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, bytes: &[u8]) -> BrowserFile {
        BrowserFile {
            name: name.to_owned(),
            mime_type: String::new(),
            bytes: bytes.to_vec(),
        }
    }

    #[test]
    fn a_file_name_cannot_end_its_part_of_the_form() {
        let form = form(&[file("a\"\r\nx: y.txt", b"one")]).unwrap();
        let boundary = form.content_type.split_once("boundary=").unwrap().1;
        assert_eq!(
            String::from_utf8(form.body).unwrap(),
            format!(
                "--{boundary}\r\ncontent-disposition: form-data; name=\"file\"; \
                 filename=\"a%22%0D%0Ax: y.txt\"\r\n\
                 content-type: application/octet-stream\r\n\r\none\r\n--{boundary}--\r\n"
            )
        );
    }

    #[test]
    fn a_page_takes_t3s_number_and_size_of_files() {
        let many = vec![file("a", b""); MAX_BROWSER_FILES + 1];
        assert!(form(&many).is_err());
        assert!(form(&many[1..]).is_ok());
        let half = vec![0; MAX_BROWSER_FILE_BYTES / 2 + 1];
        assert!(form(&[file("a", &half), file("b", &half)]).is_err());
    }
}
