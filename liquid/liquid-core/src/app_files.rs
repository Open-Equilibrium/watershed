use std::collections::BTreeMap;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT, ReadDoc, ScalarValue, Value, ValueRef};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use liquid_app_runtime::{AppSource, Asset, is_asset};
use serde::{Deserialize, Serialize};

use crate::app_draft;
use crate::attachment::PART;
use crate::model::{self, ATTACHMENT, SIZE};
use crate::store::{Store, Write};
use crate::workspace::Workspace;
use crate::{AppRuntime, AttachmentId, BlockId, Document, Error, Limit};

pub use liquid_channel::{MAX_APP_ASSET_BYTES, MAX_APP_ASSETS, MAX_APP_BYTES};

pub(crate) const FILES: &str = "files";
pub(crate) const ASSETS: &str = "assets";
const FACTS: &str = "facts";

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

fn asset(doc: &AutoCommit, assets: &ObjId, path: &str) -> Option<AppAsset> {
    let entry = model::child(doc, assets, path)?;
    let size = match doc.get(&entry, SIZE).ok()?? {
        (Value::Scalar(size), _) => match size.as_ref() {
            ScalarValue::Uint(size) => *size,
            _ => return None,
        },
        _ => return None,
    };
    Some(AppAsset {
        attachment: AttachmentId::parse(&model::string(doc, &entry, ATTACHMENT)?)?,
        size,
        facts: serde_json::from_str(&model::string(doc, &entry, FACTS)?).ok()?,
    })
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
        if asset(doc, &assets, path).as_ref() == Some(wanted) {
            continue;
        }
        let facts = serde_json::to_string(&wanted.facts).map_err(|_| Error::WrongKind)?;
        let entry = doc.put_object(&assets, path.as_str(), ObjType::Map)?;
        doc.put(&entry, ATTACHMENT, wanted.attachment.as_str())?;
        doc.put(&entry, SIZE, wanted.size)?;
        doc.put(&entry, FACTS, facts)?;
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
            if let Some(asset) = asset(doc, &assets, &item.key) {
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

    pub(crate) fn adopt_embedded(&mut self, files: &mut AppFiles) -> Result<bool, Error> {
        let embedded = files.texts.keys().filter(|name| is_asset(name));
        let embedded: Vec<String> = embedded.cloned().collect();
        let mut adopted = false;
        for name in embedded {
            let text: String = files.texts[&name].split_ascii_whitespace().collect();
            let Ok(bytes) = STANDARD.decode(text) else {
                continue;
            };
            if let Ok(facts) = self.app_runtime()?.inspect(&name, &bytes) {
                let asset = self.keep_asset(facts, &bytes)?;
                files.texts.remove(&name);
                files.assets.insert(name, asset);
                adopted = true;
            }
        }
        Ok(adopted)
    }

    pub(crate) fn settle_app_files(&mut self, app: &BlockId) -> Result<(), Error> {
        let document = Document::App(app.clone());
        let doc = self.app_doc(app)?;
        let mut held = vec![(ROOT, read_files(doc, &ROOT)?)];
        let mut adopted = false;
        for draft in app_draft::drafts(doc) {
            adopted |= model::child(doc, &draft, ASSETS).is_none();
            let files = read_files(doc, &draft)?;
            held.push((draft, files));
        }
        for (_, files) in &mut held {
            adopted |= self.adopt_embedded(files)?;
        }
        if !adopted {
            return Ok(());
        }
        let doc = self.app_doc(app)?;
        for (parent, files) in &held {
            put_files(doc, parent, files)?;
        }
        let snapshot = doc.save();
        self.docs.remove(&document);
        self.store.migrate(&[Write::Replace { document, snapshot }])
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

    use automerge::transaction::Transactable;
    use automerge::{AutoCommit, ObjType, ROOT};
    use base64::{Engine, engine::general_purpose::STANDARD};
    use liquid_app_runtime::{Asset, Confinement};

    use super::{
        ASSETS, AppAsset, AppFiles, MAX_APP_ASSET_BYTES, MAX_APP_ASSETS, MAX_APP_BYTES, put_files,
        read_files,
    };
    use crate::app_draft::{DRAFT, DRAFTS, drafts};
    use crate::store::{Store, Write};
    use crate::{
        AppRuntime, AttachmentId, BlockId, Document, Error, MemoryStore, PersonId, Workspace, model,
    };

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
    fn an_app_with_pictures_in_its_text_keeps_them_as_files_from_then_on() {
        let mut workspace =
            Workspace::create(PersonId::new("person"), MemoryStore::default()).unwrap();
        workspace.set_app_runtime(AppRuntime {
            program: "/nowhere".into(),
            confinement: Confinement::Seatbelt,
        });
        let sizes = [40_u32.to_be_bytes(), 30_u32.to_be_bytes()].concat();
        let picture = [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", &sizes[..]].concat();
        let encoded = STANDARD.encode(&picture);
        let (first, second) = encoded.split_at(20);
        let wrapped = format!("{first}\n{second}\n");
        let old = [("app.ts", "code"), ("a.png", &*wrapped), ("b.png", "%")];

        let app = BlockId::stored("app");
        let mut doc = AutoCommit::new();
        put_files(&mut doc, &ROOT, &texts(&old)).unwrap();
        let draft = doc.put_object(ROOT, DRAFT, ObjType::Map).unwrap();
        put_files(&mut doc, &draft, &texts(&old[..2])).unwrap();
        let begun = doc.put_object(ROOT, DRAFTS, ObjType::Map).unwrap();
        for (name, files) in [("one", &old[..2]), ("two", &old[..1])] {
            let draft = doc.put_object(&begun, name, ObjType::Map).unwrap();
            put_files(&mut doc, &draft, &texts(files)).unwrap();
            doc.delete(&draft, ASSETS).unwrap();
        }
        let document = Document::App(app.clone());
        let snapshot = doc.save();
        let old = Write::Replace { document, snapshot };
        workspace.store.migrate(&[old]).unwrap();

        workspace.settle_app_files(&app).unwrap();
        let heads = workspace.app_doc(&app).unwrap().get_heads();
        workspace.docs.clear();
        workspace.settle_app_files(&app).unwrap();
        let doc = workspace.app_doc(&app).unwrap();
        assert_eq!(doc.get_heads(), heads);
        let held = read_files(doc, &ROOT).unwrap();
        let drafts = drafts(doc).into_iter().map(|draft| {
            assert!(model::child(doc, &draft, ASSETS).is_some());
            read_files(doc, &draft).unwrap()
        });
        let [drafted, one, two] = drafts.collect::<Vec<_>>().try_into().unwrap();
        assert_eq!(
            held.texts,
            texts(&[("app.ts", "code"), ("b.png", "%")]).texts
        );
        assert_eq!(drafted.texts, texts(&[("app.ts", "code")]).texts);
        assert_eq!(held.assets, drafted.assets);
        assert_eq!(one, drafted);
        assert_eq!(two, texts(&[("app.ts", "code")]));
        let asset = &held.assets["a.png"];
        assert_eq!(asset.dots(), Some((40, 30)));
        assert_eq!(workspace.asset_bytes(asset).unwrap(), picture);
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
