use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc, ScalarValue, Value};
use serde::{Deserialize, Serialize};

use crate::model::{self, BLOCKS, KIND, TITLE};
use crate::{BlockId, BlockKind, Error};

const ADDRESS: &str = "address";
const ENVIRONMENT: &str = "environment";
const THREAD: &str = "thread";
const SEEN: &str = "seen";
const HEIGHT: &str = "height";

pub const MAX_CHAT_TEXT: usize = 1_000;
pub const MIN_CHAT_HEIGHT: u16 = 240;
pub const MAX_CHAT_HEIGHT: u16 = 2_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatThread {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub environment: String,
    pub thread: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chat {
    pub thread: Option<ChatThread>,
    pub height: Option<u16>,
}

impl ChatThread {
    fn check(&self) -> Result<(), Error> {
        let address = self.address.as_deref().unwrap_or_default();
        let texts = [&self.environment, &self.thread, &self.title];
        if address.len() > MAX_CHAT_TEXT || texts.iter().any(|text| text.len() > MAX_CHAT_TEXT) {
            return Err(Error::TooLong);
        }
        if self.environment.is_empty() || self.thread.is_empty() {
            return Err(Error::OutOfRange);
        }
        Ok(())
    }
}

fn put(doc: &mut AutoCommit, entry: &ObjId, chat: &ChatThread) -> Result<(), Error> {
    chat.check()?;
    match &chat.address {
        Some(address) => doc.put(entry, ADDRESS, address.as_str())?,
        None if model::string(doc, entry, ADDRESS).is_some() => doc.delete(entry, ADDRESS)?,
        None => {}
    }
    doc.put(entry, ENVIRONMENT, chat.environment.as_str())?;
    doc.put(entry, THREAD, chat.thread.as_str())?;
    doc.put(entry, TITLE, chat.title.as_str())?;
    Ok(())
}

pub(crate) fn create(
    doc: &mut AutoCommit,
    block: &BlockId,
    chat: Option<&ChatThread>,
) -> Result<(), Error> {
    let fields = [(KIND, BlockKind::Chat.name())];
    let entry = model::insert(doc, BLOCKS, block.as_str(), &fields)?;
    doc.put_object(&entry, SEEN, ObjType::Map)?;
    chat.map_or(Ok(()), |chat| put(doc, &entry, chat))
}

fn entry(doc: &AutoCommit, block: &BlockId) -> Result<ObjId, Error> {
    model::of_kind(doc, block.as_str(), BlockKind::Chat).ok_or(Error::NotFound)
}

pub(crate) fn read(doc: &AutoCommit, block: &BlockId) -> Option<Chat> {
    let entry = entry(doc, block).ok()?;
    let thread = || {
        let thread = model::string(doc, &entry, THREAD)?;
        let seen = model::child(doc, &entry, SEEN);
        Some(ChatThread {
            address: model::string(doc, &entry, ADDRESS),
            environment: model::string(doc, &entry, ENVIRONMENT)?,
            title: seen
                .and_then(|seen| model::string(doc, &seen, &thread))
                .or_else(|| model::string(doc, &entry, TITLE))
                .unwrap_or_default(),
            thread,
        })
    };
    let height = match doc.get(&entry, HEIGHT) {
        Ok(Some((Value::Scalar(value), _))) => match value.as_ref() {
            ScalarValue::Uint(height) => u16::try_from(*height).ok(),
            _ => None,
        },
        _ => None,
    };
    Some(Chat {
        thread: thread(),
        height: height.map(|height| height.clamp(MIN_CHAT_HEIGHT, MAX_CHAT_HEIGHT)),
    })
}

pub(crate) fn title(doc: &AutoCommit, block: &BlockId) -> String {
    read(doc, block)
        .and_then(|chat| chat.thread)
        .map(|thread| thread.title)
        .unwrap_or_default()
}

pub(crate) fn set(doc: &mut AutoCommit, block: &BlockId, chat: &ChatThread) -> Result<(), Error> {
    let entry = entry(doc, block)?;
    if read(doc, block).and_then(|shown| shown.thread).as_ref() == Some(chat) {
        return Err(Error::NoChange);
    }
    put(doc, &entry, chat)
}

pub(crate) fn follow_title(
    doc: &mut AutoCommit,
    block: &BlockId,
    title: &str,
) -> Result<(), Error> {
    let entry = entry(doc, block)?;
    let shown = read(doc, block)
        .and_then(|chat| chat.thread)
        .ok_or(Error::NotFound)?;
    if title.len() > MAX_CHAT_TEXT {
        return Err(Error::TooLong);
    }
    if shown.title == title {
        return Err(Error::NoChange);
    }
    let seen = model::child(doc, &entry, SEEN).ok_or(Error::NotFound)?;
    doc.put(&seen, shown.thread, title)?;
    Ok(())
}

pub(crate) fn set_height(doc: &mut AutoCommit, block: &BlockId, height: u16) -> Result<(), Error> {
    let entry = entry(doc, block)?;
    if !(MIN_CHAT_HEIGHT..=MAX_CHAT_HEIGHT).contains(&height) {
        return Err(Error::OutOfRange);
    }
    if read(doc, block).and_then(|chat| chat.height) == Some(height) {
        return Err(Error::NoChange);
    }
    doc.put(&entry, HEIGHT, u64::from(height))?;
    Ok(())
}
