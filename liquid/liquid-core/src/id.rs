use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Error;

pub(crate) fn random_bytes() -> Result<[u8; 16], Error> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::Random)?;
    Ok(bytes)
}

pub(crate) fn fresh() -> Result<String, Error> {
    let bytes = random_bytes()?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(crate) fn taken() -> Error {
    Error::Refused("That id is already in use.".into())
}

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {
        pub(crate) const KINDS: &[&str] = &[$(stringify!($name)),*];

    $(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub struct $name(String);

        impl $name {
            pub fn new() -> Result<Self, Error> {
                fresh().map(Self)
            }

            #[allow(dead_code, reason = "Action identities are read back from headers")]
            pub(crate) fn stored(key: &str) -> Self {
                Self(key.to_string())
            }

            pub fn parse(text: &str) -> Option<Self> {
                let stored = text.len() == 32
                    && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
                stored.then(|| Self(text.to_string()))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    )*};
}

ids! {
    AreaId,
    PageId,
    BlockId,
    ViewId,
    ActionId,
    FieldId,
    RowId,
    OptionId,
    ElementId,
    LineId,
    AutomationId,
    RoleId,
    ProposalId,
    SourceId,
    SourceTabId,
    ParagraphId,
    CalloutId,
    SetId,
    CliId,
    FolderId,
    #[derive(Default)]
    TabId,
    CommentId,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PersonId(String);

impl PersonId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentProfileId(String);

impl AgentProfileId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AgentProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
