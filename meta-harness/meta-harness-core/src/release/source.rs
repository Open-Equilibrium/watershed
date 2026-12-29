use std::fs::File;
use std::path::Path;
use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Certificate, Client, Response, StatusCode};
use tokio::io::AsyncWriteExt as _;

use super::{ReleaseFile, ReleaseKeys, ReleaseStatement, Version};

const ADDRESS: &str = "https://github.com/Open-Equilibrium/watershed/releases";
const KEYS: Option<ReleaseKeys> = None;
const STATEMENT: &str = "release-statement.json";
const NOTICE: &str = "recovery-notice.json";
const LARGEST_TEXT: usize = 64 * 1024;
const SILENCE: Duration = Duration::from_secs(60);
const REDIRECTS: usize = 5;

pub struct ReleaseSource {
    address: String,
    keys: ReleaseKeys,
    client: Client,
}

impl ReleaseSource {
    pub fn built_in() -> Result<Self, String> {
        #[cfg(feature = "test-harness")]
        if let Some(file) = std::env::var_os(testing::RELEASES) {
            return testing::source(Path::new(&file));
        }
        let keys = KEYS.ok_or_else(|| {
            format!(
                "This build of Meta-Harness has no release keys, so it cannot check a download \
                 and nothing was changed. Get a release from {ADDRESS} and run its `meta install`."
            )
        })?;
        Self::new(ADDRESS, keys, None)
    }

    pub(crate) fn new(
        address: &str,
        keys: ReleaseKeys,
        only: Option<Certificate>,
    ) -> Result<Self, String> {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let client = Client::builder()
            .https_only(true)
            .redirect(Policy::limited(REDIRECTS))
            .connect_timeout(SILENCE)
            .read_timeout(SILENCE);
        let client = match only {
            Some(certificate) => client.tls_certs_only([certificate]),
            None => client,
        };
        Ok(Self {
            address: address.to_owned(),
            keys,
            client: client.build().map_err(|e| self::failed(address, &e))?,
        })
    }

    pub async fn statement(
        &self,
        home: &Path,
        wanted: Option<Version>,
    ) -> Result<ReleaseStatement, String> {
        const LATEST: &str = "latest/download";
        let notice = self.text(&format!("{LATEST}/{NOTICE}")).await?;
        let notice = self.keys.newest_recovery_notice(home, notice.as_deref())?;
        let folder = wanted.map_or(LATEST.to_owned(), |version| format!("download/v{version}"));
        let sent = self.text(&format!("{folder}/{STATEMENT}")).await?;
        let sent = sent.ok_or_else(|| match wanted {
            Some(version) => format!("There is no Meta-Harness {version} at {}.", self.address),
            None => format!("There is no release of Meta-Harness at {}.", self.address),
        })?;
        let statement = self.keys.release_statement(&sent, notice.as_ref())?;
        match wanted {
            Some(wanted) if wanted != statement.version => Err(format!(
                "The release statement of Meta-Harness {wanted} is for {}.",
                statement.version
            )),
            _ => Ok(statement),
        }
    }

    pub async fn download(
        &self,
        version: Version,
        file: &ReleaseFile,
        folder: &Path,
    ) -> Result<File, String> {
        let could_not_write = |e| format!("Could not write to {}: {e}", folder.display());
        if folder.is_dir() {
            std::fs::remove_dir_all(folder).map_err(could_not_write)?;
        }
        crate::store::create_private_dir(folder)?;
        let path = format!("download/v{version}/{}", file.name);
        let mut answer = self
            .get(&path)
            .await?
            .ok_or_else(|| format!("{} is missing at {}.", file.name, self.address))?;
        let mut archive = tokio::fs::File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(folder.join(&file.name))
            .await
            .map_err(could_not_write)?;
        let mut left = file.size;
        while let Some(part) = answer.chunk().await.map_err(|e| self.failed(&e))? {
            left = left
                .checked_sub(part.len() as u64)
                .ok_or_else(|| format!("{} is larger than was signed.", file.name))?;
            archive.write_all(&part).await.map_err(could_not_write)?;
        }
        archive.flush().await.map_err(could_not_write)?;
        Ok(archive.into_std().await)
    }

    async fn text(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(mut answer) = self.get(path).await? else {
            return Ok(None);
        };
        let mut text = Vec::new();
        while let Some(part) = answer.chunk().await.map_err(|e| self.failed(&e))? {
            text.extend_from_slice(&part);
            if text.len() > LARGEST_TEXT {
                return Err(format!("{}/{path} is larger than 64 KiB.", self.address));
            }
        }
        Ok(Some(text))
    }

    async fn get(&self, path: &str) -> Result<Option<Response>, String> {
        let address = format!("{}/{path}", self.address);
        let answer = self.client.get(&address).send().await;
        let answer = answer.map_err(|e| self.failed(&e))?;
        match answer.status() {
            StatusCode::OK => Ok(Some(answer)),
            StatusCode::NOT_FOUND => Ok(None),
            status => Err(format!("{address} answered {status}. Try again later.")),
        }
    }

    fn failed(&self, error: &reqwest::Error) -> String {
        failed(&self.address, error)
    }
}

fn failed(address: &str, error: &reqwest::Error) -> String {
    let mut cause: &dyn std::error::Error = error;
    while let Some(next) = cause.source() {
        cause = next;
    }
    format!("Could not download from {address}: {cause}. Check the connection and try again.")
}

#[cfg(all(feature = "test-harness", not(debug_assertions)))]
compile_error!("test-harness lets a file name the release keys and never ships");

#[cfg(feature = "test-harness")]
mod testing {
    use super::*;

    pub const RELEASES: &str = "META_HARNESS_TEST_RELEASES";

    #[derive(serde::Deserialize)]
    struct Releases {
        address: String,
        release: super::super::PublicKey,
        recovery: super::super::PublicKey,
        certificate: String,
    }

    pub fn source(file: &Path) -> Result<ReleaseSource, String> {
        let text = std::fs::read(file).map_err(|e| e.to_string())?;
        let named: Releases = serde_json::from_slice(&text).map_err(|e| e.to_string())?;
        let keys = ReleaseKeys {
            release: named.release,
            recovery: named.recovery,
        };
        let only = Certificate::from_pem(named.certificate.as_bytes());
        ReleaseSource::new(&named.address, keys, Some(only.map_err(|e| e.to_string())?))
    }
}
