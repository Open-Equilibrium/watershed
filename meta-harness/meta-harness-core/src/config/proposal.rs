use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize, de};

use super::{Change, MAX_FIELD, Proposed, json};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SkillSource {
    pub repository: String,
    pub commit: String,
    pub license: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewed_import: Option<String>,
    pub changes: Vec<Change>,
    #[serde(default, deserialize_with = "unique")]
    pub sources: BTreeMap<String, SkillSource>,
}

impl Proposed {
    pub(crate) fn check_import(
        &self,
        base: &super::Current,
        next: &super::Blocks,
    ) -> Result<(), String> {
        if let Self::Sourced {
            reviewed_import: Some(reviewed),
            ..
        } = self
            && *reviewed
                != super::import::review_digest(base.revision, &super::values::deletes(base, next))
        {
            return Err(
                "The configuration or stored keys changed. Review the import again.".to_owned(),
            );
        }
        Ok(())
    }

    pub fn digest(&self) -> String {
        crate::hosts::digest(&json(self))
    }
}

impl Submission {
    pub(crate) fn checked(self, base_revision: u64) -> Result<Proposed, String> {
        let mut skills = BTreeSet::new();
        for change in &self.changes {
            if let Change::Skill { name, files } = change {
                if !skills.insert(name) {
                    return Err(format!("The proposal names Skill {name:?} twice."));
                }
                if files.is_none() && self.sources.contains_key(name) {
                    return Err(format!("Skill {name:?} has a source but no files."));
                }
            }
        }
        for (name, source) in &self.sources {
            if !skills.contains(name) || !source.valid() {
                return Err(format!(
                    "Invalid source for Skill {name:?}. Give its HTTPS repository in ASCII without credentials, full commit and optional license."
                ));
            }
        }
        if skills.is_empty() && self.reviewed_import.is_none() {
            Ok(Proposed::Changes(self.changes))
        } else {
            Ok(Proposed::Sourced {
                base_revision,
                reviewed_import: self.reviewed_import,
                changes: self.changes,
                sources: self.sources,
            })
        }
    }
}

impl SkillSource {
    fn valid(&self) -> bool {
        let address = &self.repository;
        address.len() <= MAX_FIELD
            && address.starts_with("https://")
            && !address.starts_with("https:///")
            && address.bytes().all(|b| b.is_ascii_graphic())
            && !address.contains(['@', '?', '#', '\\'])
            && reqwest::Url::parse(address).is_ok_and(|url| url.has_host() && url.path().len() > 1)
            && matches!(self.commit.len(), 40 | 64)
            && self.commit.bytes().all(|b| b.is_ascii_hexdigit())
            && self.license.as_ref().is_none_or(|s| {
                !s.trim().is_empty()
                    && s.len() <= MAX_FIELD
                    && !s.chars().any(visible_text::hides_in_name)
            })
    }
}

#[derive(Deserialize)]
pub(super) struct Files(#[serde(deserialize_with = "unique")] pub BTreeMap<String, String>);

pub(super) fn unique<'de, D: Deserializer<'de>, V: Deserialize<'de>>(
    input: D,
) -> Result<BTreeMap<String, V>, D::Error> {
    struct Entries<T>(std::marker::PhantomData<T>);
    impl<'de, V: Deserialize<'de>> de::Visitor<'de> for Entries<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
            out.write_str("distinct names")
        }
        fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut entries = BTreeMap::new();
            while let Some(key) = map.next_key::<String>()? {
                if entries.contains_key(&key) {
                    return Err(de::Error::custom(format!("Duplicate name {key:?}")));
                }
                let value = map.next_value().map_err(|error| {
                    de::Error::custom(format!("Invalid entry {key:?}: {error}"))
                })?;
                entries.insert(key, value);
            }
            Ok(entries)
        }
    }
    input.deserialize_map(Entries(std::marker::PhantomData))
}

pub(super) fn files<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<Option<BTreeMap<String, String>>, D::Error> {
    Ok(Option::<Files>::deserialize(input)?.map(|files| files.0))
}
