use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc, ScalarValue, Value};
use serde::{Deserialize, Serialize};

use crate::model::{self, BLOCKS, KIND, TITLE};
use crate::{BlockId, BlockKind, Error};

const ADDRESS: &str = "address";
const ENVIRONMENT: &str = "environment";
const THREAD: &str = "thread";
pub(crate) const SEEN: &str = "seen";
pub(crate) const HEIGHT: &str = "height";

pub const MAX_CONVERSATION_TEXT: usize = 1_000;
pub const MIN_CONVERSATION_HEIGHT: u16 = 360;
pub const MAX_CONVERSATION_HEIGHT: u16 = 2_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationThread {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub environment: String,
    pub thread: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Conversation {
    pub thread: Option<ConversationThread>,
    pub height: Option<u16>,
}

impl ConversationThread {
    fn check(&self) -> Result<(), Error> {
        let address = self.address.as_deref().unwrap_or_default();
        let texts = [&self.environment, &self.thread, &self.title];
        if address.len() > MAX_CONVERSATION_TEXT
            || texts.iter().any(|text| text.len() > MAX_CONVERSATION_TEXT)
        {
            return Err(Error::TooLong);
        }
        if self.environment.is_empty() || self.thread.is_empty() {
            return Err(Error::OutOfRange);
        }
        Ok(())
    }

    fn key(&self) -> String {
        serde_json::json!([self.address, self.environment, self.thread]).to_string()
    }
}

fn put(
    doc: &mut AutoCommit,
    entry: &ObjId,
    conversation: &ConversationThread,
) -> Result<(), Error> {
    conversation.check()?;
    match &conversation.address {
        Some(address) => doc.put(entry, ADDRESS, address.as_str())?,
        None if model::string(doc, entry, ADDRESS).is_some() => doc.delete(entry, ADDRESS)?,
        None => {}
    }
    doc.put(entry, ENVIRONMENT, conversation.environment.as_str())?;
    doc.put(entry, THREAD, conversation.thread.as_str())?;
    doc.put(entry, TITLE, conversation.title.as_str())?;
    Ok(())
}

pub(crate) fn create(
    doc: &mut AutoCommit,
    block: &BlockId,
    conversation: Option<&ConversationThread>,
) -> Result<(), Error> {
    let fields = [(KIND, BlockKind::Conversation.name())];
    let entry = model::insert(doc, BLOCKS, block.as_str(), &fields)?;
    doc.put_object(&entry, SEEN, ObjType::Map)?;
    conversation.map_or(Ok(()), |conversation| put(doc, &entry, conversation))
}

pub(crate) fn begin(doc: &mut AutoCommit, entry: &ObjId) -> Result<bool, Error> {
    let lacks = model::child(doc, entry, SEEN).is_none();
    if lacks {
        doc.put_object(entry, SEEN, ObjType::Map)?;
    }
    Ok(lacks)
}

fn entry(doc: &AutoCommit, block: &BlockId) -> Result<ObjId, Error> {
    model::of_kind(doc, block.as_str(), BlockKind::Conversation).ok_or(Error::NotFound)
}

pub(crate) fn read(doc: &AutoCommit, block: &BlockId) -> Option<Conversation> {
    let entry = entry(doc, block).ok()?;
    let thread = || {
        let mut thread = ConversationThread {
            address: model::string(doc, &entry, ADDRESS),
            environment: model::string(doc, &entry, ENVIRONMENT)?,
            thread: model::string(doc, &entry, THREAD)?,
            title: model::string(doc, &entry, TITLE).unwrap_or_default(),
        };
        let seen = model::child(doc, &entry, SEEN);
        if let Some(title) = seen.and_then(|seen| model::string(doc, &seen, &thread.key())) {
            thread.title = title;
        }
        Some(thread)
    };
    let height = match doc.get(&entry, HEIGHT) {
        Ok(Some((Value::Scalar(value), _))) => match value.as_ref() {
            ScalarValue::Uint(height) => u16::try_from(*height).ok(),
            _ => None,
        },
        _ => None,
    };
    Some(Conversation {
        thread: thread(),
        height: height.map(|height| height.clamp(MIN_CONVERSATION_HEIGHT, MAX_CONVERSATION_HEIGHT)),
    })
}

pub(crate) fn title(doc: &AutoCommit, block: &BlockId) -> String {
    read(doc, block)
        .and_then(|conversation| conversation.thread)
        .map(|thread| thread.title)
        .unwrap_or_default()
}

pub(crate) fn set(
    doc: &mut AutoCommit,
    block: &BlockId,
    conversation: &ConversationThread,
) -> Result<(), Error> {
    let entry = entry(doc, block)?;
    if read(doc, block).and_then(|shown| shown.thread).as_ref() == Some(conversation) {
        return Err(Error::NoChange);
    }
    put(doc, &entry, conversation)
}

pub(crate) fn follow_title(
    doc: &mut AutoCommit,
    block: &BlockId,
    title: &str,
) -> Result<(), Error> {
    let entry = entry(doc, block)?;
    let shown = read(doc, block)
        .and_then(|conversation| conversation.thread)
        .ok_or(Error::NotFound)?;
    if title.len() > MAX_CONVERSATION_TEXT {
        return Err(Error::TooLong);
    }
    if shown.title == title {
        return Err(Error::NoChange);
    }
    let seen = model::child(doc, &entry, SEEN).ok_or(Error::NotFound)?;
    doc.put(&seen, shown.key(), title)?;
    Ok(())
}

pub(crate) fn set_height(doc: &mut AutoCommit, block: &BlockId, height: u16) -> Result<(), Error> {
    let entry = entry(doc, block)?;
    if !(MIN_CONVERSATION_HEIGHT..=MAX_CONVERSATION_HEIGHT).contains(&height) {
        return Err(Error::OutOfRange);
    }
    if read(doc, block).and_then(|conversation| conversation.height) == Some(height) {
        return Err(Error::NoChange);
    }
    doc.put(&entry, HEIGHT, u64::from(height))?;
    Ok(())
}
