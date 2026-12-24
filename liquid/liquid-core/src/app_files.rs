use std::collections::BTreeMap;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc, ValueRef};
use liquid_app_runtime::{AppSource, Asset, is_asset};
use serde::{Deserialize, Serialize};

use crate::attachment::PART;
use crate::model;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{AppRuntime, AttachmentId, Error, Limit};

pub use liquid_channel::{MAX_APP_ASSET_BYTES, MAX_APP_ASSETS, MAX_APP_BYTES};

pub(crate) const FILES: &str = "files";
pub(crate) const ASSETS: &str = "assets";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AppFiles {
    pub texts: BTreeMap<String, String>,
    pub assets: BTreeMap<String, AppAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppAsset {
    pub attachment: AttachmentId,
    pub size: u64,
    pub facts: Asset,
}

fn over(name: &'static str, value: usize) -> Error {
    Error::Limit(Limit { name, value })
}

fn told(size: u64) -> String {
    match size {
        0..1_000 => format!("{size} bytes"),
        1_000..1_000_000 => format!("{:.1} KB", size as f64 / 1e3),
        _ => format!("{:.1} MB", size as f64 / 1e6),
    }
}

impl AppAsset {
    pub fn dots(&self) -> Option<(u32, u32)> {
        match self.facts {
            Asset::Picture { width, height } => Some((width, height)),
            Asset::Font(_) => None,
        }
    }

    fn described(&self) -> String {
        let kind = match &self.facts {
            Asset::Picture { width, height } => format!("Picture, {width} × {height}"),
            Asset::Font(_) => "Font".to_owned(),
        };
        let (size, id) = (told(self.size), &self.attachment);
        format!("{kind}, {size}\nSHA-256 {id}\n")
    }
}

impl AppFiles {
    pub fn source(&self) -> AppSource {
        let facts = |(name, asset): (&String, &AppAsset)| (name.clone(), asset.facts.clone());
        AppSource {
            texts: self.texts.clone(),
            assets: self.assets.iter().map(facts).collect(),
        }
    }

    pub fn described(&self) -> BTreeMap<String, String> {
        let assets = self.assets.iter();
        let assets = assets.map(|(name, asset)| (name.clone(), asset.described()));
        self.texts.clone().into_iter().chain(assets).collect()
    }

    pub fn picture(&self, name: &str) -> Option<(&AppAsset, (u32, u32))> {
        let asset = self.assets.get(name)?;
        Some((asset, asset.dots()?))
    }

    pub(crate) fn check(&self) -> Result<(), Error> {
        if let Some(name) = self.texts.keys().find(|name| is_asset(name)) {
            return Err(Error::App(format!(
                "{name}: a picture or font is a file, not text; add it with liq app draft write <app> {name} --file <file>"
            )));
        }
        if self.texts.values().map(String::len).sum::<usize>() > MAX_APP_BYTES {
            return Err(over("MAX_APP_BYTES", MAX_APP_BYTES));
        }
        if self.assets.len() > MAX_APP_ASSETS {
            return Err(over("MAX_APP_ASSETS", MAX_APP_ASSETS));
        }
        let sizes = self.assets.values().map(|asset| asset.size);
        if sizes.fold(0, u64::saturating_add) > MAX_APP_ASSET_BYTES as u64 {
            return Err(over("MAX_APP_ASSET_BYTES", MAX_APP_ASSET_BYTES));
        }
        Ok(())
    }
}

fn map(doc: &mut AutoCommit, parent: &ObjId, name: &str) -> Result<ObjId, Error> {
    Ok(match model::child(doc, parent, name) {
        Some(map) => map,
        None => doc.put_object(parent, name, ObjType::Map)?,
    })
}

fn keep_only<T>(
    doc: &mut AutoCommit,
    map: &ObjId,
    kept: &BTreeMap<String, T>,
) -> Result<(), Error> {
    let stored: Vec<String> = doc
        .map_range(map, ..)
        .filter(|item| !kept.contains_key::<str>(item.key.as_ref()))
        .map(|item| item.key.to_string())
        .collect();
    for path in stored {
        doc.delete(map, path.as_str())?;
    }
    Ok(())
}

pub(crate) fn stored_asset(text: &str) -> Option<AppAsset> {
    if !text.starts_with('{') {
        return None;
    }
    let asset: AppAsset = serde_json::from_str(text).ok()?;
    AttachmentId::parse(asset.attachment.as_str()).map(|_| asset)
}

pub(crate) fn put_files(
    doc: &mut AutoCommit,
    parent: &ObjId,
    files: &AppFiles,
) -> Result<(), Error> {
    let texts = map(doc, parent, FILES)?;
    keep_only(doc, &texts, &files.texts)?;
    for (path, text) in &files.texts {
        match model::child(doc, &texts, path) {
            Some(file) => doc.update_text(&file, text)?,
            None => {
                let file = doc.put_object(&texts, path.as_str(), ObjType::Text)?;
                doc.splice_text(&file, 0, 0, text)?;
            }
        }
    }
    let assets = map(doc, parent, ASSETS)?;
    keep_only(doc, &assets, &files.assets)?;
    for (path, wanted) in &files.assets {
        let wanted = serde_json::to_string(wanted).map_err(|_| Error::WrongKind)?;
        if model::string(doc, &assets, path).as_ref() != Some(&wanted) {
            doc.put(&assets, path.as_str(), wanted)?;
        }
    }
    Ok(())
}

pub(crate) fn read_files(doc: &AutoCommit, parent: &ObjId) -> Result<AppFiles, Error> {
    let mut files = AppFiles::default();
    if let Some(texts) = model::child(doc, parent, FILES) {
        for item in doc.map_range(&texts, ..) {
            if let ValueRef::Object(ObjType::Text) = item.value {
                files
                    .texts
                    .insert(item.key.to_string(), doc.text(item.id())?);
            }
        }
    }
    if let Some(assets) = model::child(doc, parent, ASSETS) {
        for item in doc.map_range(&assets, ..) {
            let text = model::string(doc, &assets, &item.key);
            if let Some(asset) = text.and_then(|text| stored_asset(&text)) {
                files.assets.insert(item.key.to_string(), asset);
            }
        }
    }
    Ok(files)
}

impl AppRuntime {
    pub fn inspect(&self, name: &str, bytes: &[u8]) -> Result<Asset, Error> {
        liquid_app_runtime::inspect(&self.program, self.confinement, name, bytes)
            .map_err(|error| Error::App(format!("{name}: {}", error.message())))
    }
}

impl<S: Store> Workspace<S> {
    pub fn asset_bytes(&mut self, asset: &AppAsset) -> Result<Vec<u8>, Error> {
        let mut bytes = Vec::new();
        for index in 0..asset.size.div_ceil(PART as u64) {
            let part = self.store.part(&asset.attachment, index)?;
            bytes.extend(part.ok_or(Error::NotFound)?);
        }
        if bytes.len() as u64 != asset.size {
            return Err(Error::NotFound);
        }
        Ok(bytes)
    }

    pub fn keep_asset(&mut self, facts: Asset, bytes: &[u8]) -> Result<AppAsset, Error> {
        let owner = crate::Actor::Person(self.owner().clone());
        let mut upload = self.begin_upload(&owner, bytes.len() as u64)?;
        if let Err(error) = self.upload(&mut upload, bytes) {
            let _ = self.discard_upload(upload);
            return Err(error);
        }
        let stored = self.finish_upload(upload)?;
        Ok(AppAsset {
            attachment: stored.id,
            size: stored.size,
            facts,
        })
    }

    pub(crate) fn check_stored(&mut self, path: &str, asset: &AppAsset) -> Result<(), Error> {
        let named = match asset.facts {
            Asset::Picture { .. } => liquid_app_runtime::is_picture(path),
            Asset::Font(_) => liquid_app_runtime::is_font(path),
        };
        if !named {
            let kinds = ".png, .jpg, .gif, .webp, .woff2, .woff, .ttf or .otf";
            return Err(Error::App(format!(
                "{path}: a picture or font ends in {kinds}"
            )));
        }
        if self.store.attachment_size(&asset.attachment)? != Some(asset.size) {
            return Err(Error::NotFound);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use liquid_app_runtime::Asset;

    use super::{AppAsset, AppFiles, MAX_APP_ASSET_BYTES, MAX_APP_ASSETS, MAX_APP_BYTES};
    use crate::{AttachmentId, Error};

    fn texts(files: &[(&str, &str)]) -> AppFiles {
        let files = files.iter().map(|(path, text)| (*path, *text));
        AppFiles {
            texts: files
                .map(|(path, text)| (path.into(), text.into()))
                .collect(),
            assets: BTreeMap::new(),
        }
    }

    #[test]
    fn the_files_of_an_app_end_at_their_limits() {
        let assets = |count: usize, size: usize| {
            let asset = AppAsset {
                attachment: AttachmentId::parse(&"a".repeat(64)).unwrap(),
                size: size as u64,
                facts: Asset::Picture {
                    width: 1,
                    height: 1,
                },
            };
            let named = (0..count).map(|at| (format!("{at}.png"), asset.clone()));
            AppFiles {
                texts: BTreeMap::new(),
                assets: named.collect(),
            }
        };
        let text = |bytes: usize| texts(&[("a.ts", &"x".repeat(bytes))]);
        let half = MAX_APP_ASSET_BYTES / 2;
        for (fits, over, name) in [
            (
                text(MAX_APP_BYTES),
                text(MAX_APP_BYTES + 1),
                "MAX_APP_BYTES",
            ),
            (
                assets(MAX_APP_ASSETS, 1),
                assets(MAX_APP_ASSETS + 1, 1),
                "MAX_APP_ASSETS",
            ),
            (assets(2, half), assets(2, half + 1), "MAX_APP_ASSET_BYTES"),
        ] {
            fits.check().unwrap();
            let refused = over.check().unwrap_err();
            assert!(
                matches!(&refused, Error::Limit(limit) if limit.name == name),
                "{refused:?}"
            );
        }
    }
}
