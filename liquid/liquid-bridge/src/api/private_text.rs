use std::path::Path;
use std::sync::Mutex;

use liquid_core::{PrivateText, PrivateTextStore};

use crate::keys::{Keys, PRIVATE_TEXT_KEYS, private_text_key};
use crate::opening::SessionLock;

#[flutter_rust_bridge::frb(opaque)]
pub struct LiquidPrivateText {
    store: Mutex<PrivateTextStore>,
    _lock: SessionLock,
}

pub struct BridgePrivateText {
    pub text: Option<Vec<u8>>,
    pub set_aside: Option<String>,
}

impl LiquidPrivateText {
    pub fn open(dir: String) -> Result<LiquidPrivateText, String> {
        Self::open_with(Path::new(&dir), &PRIVATE_TEXT_KEYS)
    }

    pub(crate) fn open_with(dir: &Path, keys: &dyn Keys) -> Result<Self, String> {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        meta_harness_core::owner_only(dir, true)?;
        let lock = SessionLock::take(&dir.join("private-text.lock"))?
            .ok_or("another Liquid session holds the private texts")?;
        let key = private_text_key(keys)?;
        let store = PrivateTextStore::open(dir, &key).map_err(|error| error.to_string())?;
        Ok(Self {
            store: Mutex::new(store),
            _lock: lock,
        })
    }

    pub fn names(&self) -> Result<Vec<String>, String> {
        self.with(PrivateTextStore::names)
    }

    pub fn read(&self, name: String) -> Result<BridgePrivateText, String> {
        let (text, set_aside) = match self.with(|store| store.read(&name))? {
            PrivateText::Missing => (None, None),
            PrivateText::Kept(text) => (Some(text), None),
            PrivateText::SetAside(path) => (None, Some(path.display().to_string())),
        };
        Ok(BridgePrivateText { text, set_aside })
    }

    pub fn write(&self, name: String, text: Vec<u8>) -> Result<(), String> {
        self.with(|store| store.write(&name, text))
    }

    pub fn remove(&self, name: String) -> Result<(), String> {
        self.with(|store| store.remove(&name))
    }

    pub fn set_aside(&self, name: String) -> Result<String, String> {
        self.with(|store| store.set_aside(&name))
            .map(|path| path.display().to_string())
    }

    fn with<T>(
        &self,
        run: impl FnOnce(&PrivateTextStore) -> std::io::Result<T>,
    ) -> Result<T, String> {
        let store = self
            .store
            .lock()
            .map_err(|_| "the encrypted store stopped".to_string())?;
        run(&store).map_err(|error| error.to_string())
    }
}
