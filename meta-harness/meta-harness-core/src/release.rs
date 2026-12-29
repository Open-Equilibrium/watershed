pub(crate) mod archive;
mod source;
#[cfg(any(test, feature = "test-harness"))]
#[allow(clippy::unwrap_used)]
pub mod testing;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use crate::util::hex;
pub use source::ReleaseSource;

const PRODUCT: &str = "meta-harness";
const NOTICE_FILE: &str = "recovery-notice.json";
const LARGEST_ARCHIVE: u64 = 1024 * 1024 * 1024;
const LARGEST_UNPACKED: u64 = 2 * LARGEST_ARCHIVE;
const MOST_ENTRIES: usize = 20_000;

pub type PublicKey = [u8; 32];

#[derive(Clone, Copy, Debug)]
pub struct ReleaseKeys {
    pub release: PublicKey,
    pub recovery: PublicKey,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(try_from = "String")]
pub struct Version([u64; 3]);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct ReleaseStatement {
    product: String,
    pub version: Version,
    pub api_version: u32,
    files: BTreeMap<String, ReleaseFile>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct ReleaseFile {
    pub name: String,
    pub size: u64,
    pub unpacked: u64,
    sha256: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct RecoveryNotice {
    pub(crate) number: u64,
    #[serde(deserialize_with = "public_key")]
    release_key: PublicKey,
    withdrawn: BTreeSet<Version>,
}

#[derive(Clone, Copy)]
struct Kind {
    name: &'static str,
    key: &'static str,
    format: &'static str,
}

const RELEASE: Kind = Kind {
    name: "release statement",
    key: "release key",
    format: "watershed-release-1",
};

const RECOVERY: Kind = Kind {
    name: "recovery notice",
    key: "recovery key",
    format: "watershed-recovery-1",
};

#[derive(Deserialize)]
struct Signed {
    statement: String,
    signature: String,
}

#[derive(Deserialize)]
struct Format {
    format: String,
}

impl ReleaseKeys {
    pub fn release_statement(
        &self,
        sent: &[u8],
        recovery: Option<&RecoveryNotice>,
    ) -> Result<ReleaseStatement, String> {
        let key = recovery.map_or(self.release, |notice| notice.release_key);
        let release: ReleaseStatement = RELEASE.read(sent, &key)?;
        if release.product != PRODUCT {
            return Err(format!(
                "The release statement is for {}, not for Meta-Harness.",
                release.product
            ));
        }
        if !release.files.values().all(|file| plain_name(&file.name)) {
            return Err(RELEASE.damaged());
        }
        if recovery.is_some_and(|notice| notice.withdrawn.contains(&release.version)) {
            return Err(format!("Meta-Harness {} was withdrawn.", release.version));
        }
        Ok(release)
    }

    pub fn recovery_notice(&self, sent: &[u8]) -> Result<RecoveryNotice, String> {
        let notice: RecoveryNotice = RECOVERY.read(sent, &self.recovery)?;
        if notice.release_key == self.recovery {
            return Err(RECOVERY.damaged());
        }
        Ok(notice)
    }

    pub fn newest_recovery_notice(
        &self,
        home: &Path,
        sent: Option<&[u8]>,
    ) -> Result<Option<RecoveryNotice>, String> {
        let path = home.join(NOTICE_FILE);
        let _alone = sent.map(|_| alone(&path)).transpose()?;
        let known = match std::fs::read(&path) {
            Ok(known) => Some(self.recovery_notice(&known)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("Could not read {}: {error}", path.display())),
        };
        let Some(sent) = sent else {
            return Ok(known);
        };
        let new = self.recovery_notice(sent)?;
        if let Some(known) = known.filter(|known| known.number >= new.number) {
            return Ok(Some(known));
        }
        crate::store::write_private(&path, &String::from_utf8_lossy(sent))?;
        Ok(Some(new))
    }
}

fn alone(file: &Path) -> Result<std::fs::File, String> {
    let path = file.with_extension("lock");
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path);
    lock.and_then(|lock| lock.lock().map(|()| lock))
        .map_err(|e| format!("Could not lock {}: {e}", path.display()))
}

impl ReleaseStatement {
    pub fn newer_file(&self, installed: Version, platform: &str) -> Result<&ReleaseFile, String> {
        let version = self.version;
        if version <= installed {
            return Err(format!(
                "Meta-Harness {version} is not newer than the installed {installed}."
            ));
        }
        self.file(platform)
    }

    pub fn unpack(
        &self,
        platform: &str,
        archive: &mut (impl Read + Seek),
        folder: &Path,
    ) -> Result<PathBuf, String> {
        let (version, file) = (self.version, self.file(platform)?);
        let unreadable = |e| format!("Could not read {}: {e}", file.name);
        archive.rewind().map_err(unreadable)?;
        file.check(&mut *archive)?;
        archive.rewind().map_err(unreadable)?;
        let contents = archive::Contents {
            root: format!("{PRODUCT}-{version}-{platform}"),
            info: format!("{version}\n{platform}\n"),
            size: file.unpacked,
            most_entries: MOST_ENTRIES,
        };
        archive::unpack(archive, folder, &contents)
    }

    fn file(&self, platform: &str) -> Result<&ReleaseFile, String> {
        let version = self.version;
        let file = self
            .files
            .get(platform)
            .ok_or_else(|| format!("Meta-Harness {version} has no file for {platform}."))?;
        if file.size > LARGEST_ARCHIVE || file.unpacked > LARGEST_UNPACKED {
            return Err(format!(
                "Meta-Harness {version} is larger than this version can unpack. Install it by hand."
            ));
        }
        Ok(file)
    }
}

impl ReleaseFile {
    pub fn check(&self, content: impl Read) -> Result<(), String> {
        let mut digest = Sha256::new();
        let mut content = content.take(self.size.saturating_add(1));
        let mut part = vec![0; 64 * 1024];
        let mut size = 0;
        loop {
            match content.read(&mut part) {
                Ok(0) => break,
                Ok(length) => {
                    digest.update(&part[..length]);
                    size += length as u64;
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(format!("Could not read {}: {error}", self.name)),
            }
        }
        if size != self.size || hex(&digest.finalize()) != self.sha256 {
            return Err(format!("{} is not the file that was released.", self.name));
        }
        Ok(())
    }
}

impl Kind {
    fn read<T: DeserializeOwned>(self, sent: &[u8], key: &PublicKey) -> Result<T, String> {
        let signed: Signed = serde_json::from_slice(sent).map_err(|_| self.damaged())?;
        let signature = STANDARD
            .decode(&signed.signature)
            .map_err(|_| self.damaged())?;
        UnparsedPublicKey::new(&ED25519, key)
            .verify(signed.statement.as_bytes(), &signature)
            .map_err(|_| format!("The {} is not signed with the {}.", self.name, self.key))?;
        let Format { format } =
            serde_json::from_str(&signed.statement).map_err(|_| self.damaged())?;
        if format != self.format {
            return Err(format!(
                "The {} has a form this Meta-Harness does not know. Install the release by hand.",
                self.name
            ));
        }
        serde_json::from_str(&signed.statement).map_err(|_| self.damaged())
    }

    fn damaged(self) -> String {
        format!("The {} is damaged.", self.name)
    }
}

impl FromStr for Version {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let number = |part: &str| {
            let plain = part.bytes().all(|byte| byte.is_ascii_digit())
                && (part == "0" || !part.starts_with('0'));
            plain.then(|| part.parse().ok()).flatten()
        };
        text.split('.')
            .map(number)
            .collect::<Option<Vec<u64>>>()
            .and_then(|parts| parts.try_into().ok())
            .map(Self)
            .ok_or_else(|| format!("{text:?} is not a release version."))
    }
}

impl TryFrom<String> for Version {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

fn plain_name(name: &str) -> bool {
    !windows_device(name)
        && !name.is_empty()
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn windows_device(name: &str) -> bool {
    let name = name.split('.').next().unwrap_or(name);
    let name = name.trim_end().to_ascii_lowercase();
    let numbered = |rest: &str| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit();
    ["con", "prn", "aux", "nul", "conin$", "conout$"].contains(&name.as_str())
        || ["com", "lpt"]
            .iter()
            .any(|port| name.strip_prefix(port).is_some_and(numbered))
}

fn public_key<'de, D: serde::Deserializer<'de>>(from: D) -> Result<PublicKey, D::Error> {
    let text = String::deserialize(from)?;
    STANDARD
        .decode(text)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| serde::de::Error::custom("not a public key"))
}
