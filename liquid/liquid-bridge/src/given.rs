use liquid_core::{
    ActionId, AgentProfileId, AreaId, AttachmentId, AutomationId, BlockId, CalloutId, CliId,
    CommentId, ElementId, FieldId, FolderId, LineId, OptionId, PageId, Place, ProposalId, RoleId,
    RowId, SetId, SourceId, SourceTabId, TabId, ViewId,
};

use crate::api::workspace::MAX_WINDOW;

pub(crate) trait Text {
    fn text(&self) -> Option<&str>;
}

impl Text for String {
    fn text(&self) -> Option<&str> {
        Some(self)
    }
}

impl Text for Option<String> {
    fn text(&self) -> Option<&str> {
        self.as_deref()
    }
}

pub(crate) trait Identity: Sized {
    fn read(text: &str) -> Option<Self>;
}

macro_rules! identities {
    ($($name:ident),* $(,)?) => {$(
        impl Identity for $name {
            fn read(text: &str) -> Option<Self> {
                Self::parse(text)
            }
        }
    )*};
}

identities! {
    ActionId, AreaId, AttachmentId, AutomationId, BlockId, CalloutId, CliId, CommentId, ElementId, FieldId, FolderId,
    LineId, OptionId, PageId, ProposalId, RoleId, RowId, SetId, SourceId, SourceTabId, TabId, ViewId,
}

impl Identity for liquid_core::LibraryItem {
    fn read(text: &str) -> Option<Self> {
        PageId::parse(text).map(Self::Page)
    }
}

pub(crate) trait Given: Sized {
    fn take(text: Option<&str>, what: &str) -> Result<Self, String>;
}

impl<T: Identity> Given for T {
    fn take(text: Option<&str>, what: &str) -> Result<Self, String> {
        text.and_then(T::read)
            .ok_or_else(|| format!("{what} is missing or no identity"))
    }
}

impl<T: Identity> Given for Option<T> {
    fn take(text: Option<&str>, what: &str) -> Result<Self, String> {
        text.map(|text| T::take(Some(text), what)).transpose()
    }
}

impl Given for String {
    fn take(text: Option<&str>, what: &str) -> Result<Self, String> {
        text.map(str::to_owned)
            .ok_or_else(|| format!("{what} is missing"))
    }
}

impl Given for AgentProfileId {
    fn take(text: Option<&str>, what: &str) -> Result<Self, String> {
        String::take(text, what).map(Self::new)
    }
}

pub(crate) fn given<T: Given>(text: &impl Text, what: &str) -> Result<T, String> {
    T::take(text.text(), what)
}

pub(crate) fn each_given<T: Given>(texts: &[String], what: &str) -> Result<Vec<T>, String> {
    texts.iter().map(|text| given(text, what)).collect()
}

pub(crate) fn known<T: Identity>(text: &str, refusal: &str) -> Result<T, String> {
    T::read(text).ok_or_else(|| refusal.to_owned())
}

pub(crate) fn stored(attachment: &str) -> Result<AttachmentId, String> {
    known(attachment, "attachment is no attachment name")
}

pub(crate) fn needed<'a, T>(value: &'a Option<T>, what: &str) -> Result<&'a T, String> {
    value.as_ref().ok_or_else(|| format!("{what} is missing"))
}

pub(crate) fn each<A, B>(
    items: &[A],
    one: impl Fn(&A) -> Result<B, String>,
) -> Result<Vec<B>, String> {
    items.iter().map(one).collect()
}

pub(crate) fn place<T: Identity>(last: bool, after: &impl Text) -> Result<Place<T>, String> {
    match (last, after.text()) {
        (true, Some(_)) => Err("after and last cannot both be set".into()),
        (true, None) => Ok(Place::Last),
        (false, _) => after_or(Place::First, after, "after"),
    }
}

pub(crate) fn after_or<T: Identity>(
    none: Place<T>,
    after: &impl Text,
    what: &str,
) -> Result<Place<T>, String> {
    Ok(given::<Option<T>>(after, what)?.map_or(none, Place::After))
}

pub(crate) fn units(value: i64, what: &str) -> Result<usize, String> {
    usize::try_from(value).map_err(|_| format!("{what} is negative"))
}

pub(crate) fn window(start: i64, limit: i64) -> Result<(usize, usize), String> {
    Ok((
        units(start, "start")?,
        units(limit.min(MAX_WINDOW), "limit")?,
    ))
}
