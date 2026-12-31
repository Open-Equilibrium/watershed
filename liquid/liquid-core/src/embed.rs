use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId};
use serde::{Deserialize, Serialize};

use crate::model::{self, BLOCKS, KIND, NAME};
use crate::{BlockId, BlockKind, Error, PersonId};

pub(crate) const ADDRESS: &str = "address";
const ENTERED: &str = "entered";

pub const MAX_EMBED_TEXT: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Embed {
    pub name: String,
    pub address: String,
}

fn entered(person: &PersonId, address: &str) -> String {
    format!("{} {address}", person.as_str())
}

impl Embed {
    pub fn checked(mut self) -> Result<Self, Error> {
        let address = url::Url::parse(&self.address).map_err(|_| Error::OutOfRange)?;
        let bare = address.username().is_empty() && address.password().is_none();
        if !matches!(address.scheme(), "http" | "https") || !bare {
            return Err(Error::OutOfRange);
        }
        self.address = address.into();
        if self.name.len() > MAX_EMBED_TEXT || self.address.len() > MAX_EMBED_TEXT {
            return Err(Error::TooLong);
        }
        Ok(self)
    }

    fn put(
        self,
        doc: &mut AutoCommit,
        entry: &ObjId,
        person: Option<&PersonId>,
    ) -> Result<(), Error> {
        doc.put(entry, NAME, self.name)?;
        let by = person.map(|person| entered(person, &self.address));
        doc.put(entry, ENTERED, by.unwrap_or_default())?;
        doc.put(entry, ADDRESS, self.address)?;
        Ok(())
    }
}

pub(crate) fn create(
    doc: &mut AutoCommit,
    block: &BlockId,
    embed: &Embed,
    person: Option<&PersonId>,
) -> Result<(), Error> {
    let embed = embed.clone().checked()?;
    let fields = [(KIND, BlockKind::Embed.name())];
    let entry = model::insert(doc, BLOCKS, block.as_str(), &fields)?;
    embed.put(doc, &entry, person)
}

pub(crate) fn read(doc: &AutoCommit, block: &BlockId, person: &PersonId) -> Option<(Embed, bool)> {
    let entry = model::of_kind(doc, block.as_str(), BlockKind::Embed)?;
    let address = model::string(doc, &entry, ADDRESS)?;
    let mine = model::string(doc, &entry, ENTERED) == Some(entered(person, &address));
    let name = model::string(doc, &entry, NAME).unwrap_or_default();
    Some((Embed { name, address }.checked().ok()?, mine))
}

pub(crate) fn set(
    doc: &mut AutoCommit,
    block: &BlockId,
    embed: &Embed,
    person: Option<&PersonId>,
) -> Result<(), Error> {
    let entry = model::of_kind(doc, block.as_str(), BlockKind::Embed).ok_or(Error::NotFound)?;
    let embed = embed.clone().checked()?;
    let text = |key| model::string(doc, &entry, key).unwrap_or_default();
    let same = text(NAME) == embed.name && text(ADDRESS) == embed.address;
    if same && person.is_none_or(|person| text(ENTERED) == entered(person, &embed.address)) {
        return Err(Error::NoChange);
    }
    embed.put(doc, &entry, person)
}
