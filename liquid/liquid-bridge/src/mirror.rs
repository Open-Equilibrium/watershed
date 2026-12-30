mod automation;
pub(crate) mod browser;
mod capability;
mod cells;
mod chart;
mod comment;
mod conversation;
pub(crate) mod database;
mod drawing;
mod git;
mod history;
mod host;
mod host_notices;
mod joined;
mod linked_thread;
mod local_model;
pub(crate) mod markdown;
mod moving;
mod mutation;
mod provider_setup;
mod resource;
mod role;
mod routine_request;
mod section;
mod several_rows;
mod shared;
pub(crate) mod source;
mod table_files;
mod templates;
mod thread_tools;
mod timeline;
mod visible;
mod workspace;

pub(crate) use workspace::applied;

use std::collections::BTreeMap;
use std::path::PathBuf;

use liquid_core::{
    ActionId, AgentProfileId, AreaId, AttachmentId, AutomationId, BlockId, CliId, CommentId,
    ElementId, FieldId, FolderId, LineId, OptionId, PageId, ParagraphId, PersonId, ProposalId,
    RoleId, RowId, SetId, SourceId, SourceTabId, TabId, ViewId,
};

pub(crate) trait Mirror<T> {
    fn mirror(self) -> T;
}

macro_rules! as_is {
    ($($kind:ty),* $(,)?) => {$(
        impl crate::mirror::Mirror<$kind> for $kind {
            fn mirror(self) -> $kind {
                self
            }
        }
    )*};
}

macro_rules! as_text {
    ($($name:ident),* $(,)?) => {$(
        impl Mirror<String> for $name {
            fn mirror(self) -> String {
                self.to_string()
            }
        }
    )*};
}

macro_rules! as_count {
    ($($kind:ty),*) => {$(
        impl Mirror<i64> for $kind {
            fn mirror(self) -> i64 {
                i64::try_from(self).unwrap_or(i64::MAX)
            }
        }
    )*};
}

pub(crate) use as_is;

as_is!(String, bool, f64, u8, u16, u32, u64, i64);
as_count!(u8, u16, u32, u64, usize);
as_text! {
    ActionId, AgentProfileId, AreaId, AttachmentId, AutomationId, BlockId, CliId, CommentId,
    ElementId, FieldId, FolderId, LineId, OptionId, PageId, ParagraphId, ProposalId, RoleId, RowId, SetId,
    SourceId, SourceTabId, TabId, ViewId,
}

impl Mirror<String> for PersonId {
    fn mirror(self) -> String {
        self.as_str().to_owned()
    }
}

impl Mirror<String> for PathBuf {
    fn mirror(self) -> String {
        self.to_string_lossy().into_owned()
    }
}

impl<A: Mirror<B>, B> Mirror<Option<B>> for Option<A> {
    fn mirror(self) -> Option<B> {
        self.map(Mirror::mirror)
    }
}

impl<A: Mirror<B>, B> Mirror<Vec<B>> for Vec<A> {
    fn mirror(self) -> Vec<B> {
        self.into_iter().map(Mirror::mirror).collect()
    }
}

impl<K, V, B> Mirror<Vec<B>> for BTreeMap<K, V>
where
    (K, V): Mirror<B>,
{
    fn mirror(self) -> Vec<B> {
        self.into_iter().map(Mirror::mirror).collect()
    }
}

impl<A: Mirror<(K, V)>, K: Ord, V> Mirror<BTreeMap<K, V>> for Vec<A> {
    fn mirror(self) -> BTreeMap<K, V> {
        self.into_iter().map(Mirror::mirror).collect()
    }
}

pub(crate) fn fitting(count: Option<u64>) -> Option<i64> {
    count.and_then(|count| i64::try_from(count).ok())
}

macro_rules! mirrors {
    (@ $value:ident $field:ident) => { crate::mirror::Mirror::mirror($value.$field) };
    (@ $value:ident $field:ident $given:expr) => { $given };
    ($(($value:ident: $from:ty) -> $to:ident {
        $($field:ident $(: $given:expr)?),* $(,)?
    })*) => {$(
        impl crate::mirror::Mirror<$to> for $from {
            fn mirror(self) -> $to {
                let $value = self;
                $to { $($field: crate::mirror::mirrors!(@ $value $field $($given)?)),* }
            }
        }
    )*};
}
pub(crate) use mirrors;

macro_rules! same_kinds {
    ($($bridge:ident = $core:ident { $($kind:ident),* $(,)? })*) => {$(
        impl crate::mirror::Mirror<$core> for $bridge {
            fn mirror(self) -> $core {
                match self { $(Self::$kind => $core::$kind),* }
            }
        }

        impl crate::mirror::Mirror<$bridge> for $core {
            fn mirror(self) -> $bridge {
                match self { $(Self::$kind => $bridge::$kind),* }
            }
        }
    )*};
}
pub(crate) use same_kinds;

macro_rules! same_fields {
    ($($bridge:ident = $core:ident { $($field:ident),* $(,)? })*) => {$(
        crate::mirror::mirrors! {
            (value: $core) -> $bridge { $($field),* }
            (value: $bridge) -> $core { $($field),* }
        }
    )*};
}
pub(crate) use same_fields;

macro_rules! from_mirror {
    ($($from:ident => $to:ident),* $(,)?) => {$(
        impl From<$from> for $to {
            fn from(value: $from) -> Self {
                crate::mirror::Mirror::mirror(value)
            }
        }
    )*};
}
pub(crate) use from_mirror;
