use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::Value;

use crate::{ShownLines, ShownName, ShownText};

pub(crate) trait Answer: Sized {
    fn of(value: &Value) -> Self;

    fn read(value: &Value) -> Option<Self>;

    fn item(value: &Value) -> Option<Self> {
        Self::read(value)
    }
}

macro_rules! plain {
    ($($name:ty: $read:expr;)*) => {$(
        impl Answer for $name {
            fn of(value: &Value) -> Self {
                Self::read(value).unwrap_or_default()
            }

            fn read(value: &Value) -> Option<Self> {
                $read(value)
            }
        }
    )*};
}

plain! {
    String: optional;
    ShownName: optional;
    ShownText: optional;
    ShownLines: optional;
    PathBuf: optional;
    bool: Value::as_bool;
    f64: Value::as_f64;
    u64: Value::as_u64;
    u32: |value: &Value| value.as_u64().map(|n| u32::try_from(n).unwrap_or(u32::MAX));
}

impl Answer for () {
    fn of(_: &Value) {}

    fn read(_: &Value) -> Option<()> {
        Some(())
    }
}

impl<T: Answer> Answer for Option<T> {
    fn of(value: &Value) -> Self {
        T::read(value)
    }

    fn read(value: &Value) -> Option<Self> {
        Some(T::read(value))
    }
}

impl<T: Answer> Answer for Vec<T> {
    fn of(value: &Value) -> Self {
        each(value).filter_map(T::item).collect()
    }

    fn read(value: &Value) -> Option<Self> {
        value.is_array().then(|| Self::of(value))
    }
}

impl<T: Answer> Answer for BTreeMap<String, T> {
    fn of(value: &Value) -> Self {
        let entries = value.as_object().into_iter().flatten();
        entries
            .filter_map(|(key, entry)| Some((key.clone(), T::read(entry)?)))
            .collect()
    }

    fn read(value: &Value) -> Option<Self> {
        value.is_object().then(|| Self::of(value))
    }
}

pub(crate) trait Reply: Sized {
    fn reply(tag: &str, value: Value) -> Result<Self, String>;
}

impl<T: Answer> Reply for T {
    fn reply(_: &str, value: Value) -> Result<Self, String> {
        Ok(Self::of(&value))
    }
}

macro_rules! answers {
    (strict $($(#[$meta:meta])* pub struct $name:ident $(of $sent:literal)? {
        $(pub $field:ident: $type:ty $(= $place:literal)?),* $(,)?
    })*) => {$(
        $(#[$meta])*
        pub struct $name {
            $($(#[serde(alias = $place)])? pub $field: $type),*
        }

        impl $crate::t3::answer::Reply for $name {
            fn reply(tag: &str, value: serde_json::Value) -> Result<Self, String> {
                serde_json::from_value(value)
                    .map_err(|e| format!("T3 answered {tag} unexpectedly: {e}"))
            }
        }
    )*};
    ($($(#[$meta:meta])* pub struct $name:ident $(of $sent:literal)? {
        $($(#[$field_meta:meta])* pub $field:ident: $type:ty
            $(= $place:literal $($required:ident)?)? $(=> $reader:expr)?),* $(,)?
    })*) => {$(
        $(#[$meta])*
        pub struct $name {
            $($(#[$field_meta])* pub $field: $type),*
        }

        impl $crate::t3::answer::Answer for $name {
            fn of(value: &serde_json::Value) -> Self {
                Self {
                    $($field: answers!(@field value, $field, [$($place)?] [$($reader)?])),*
                }
            }

            fn read(value: &serde_json::Value) -> Option<Self> {
                value.is_object().then(|| Self::item(value)).flatten()
            }

            fn item(value: &serde_json::Value) -> Option<Self> {
                let complete = true
                    $($($(&& answers!(@$required value, $place, $type))?)?)*;
                complete.then(|| Self::of(value))
            }
        }
    )*};
    (@nonblank $value:ident, $place:literal, $type:ty) => {
        $crate::t3::answer::at($value, $place).as_str().is_some_and(|s| !s.trim().is_empty())
    };
    (@required $value:ident, $place:literal, $type:ty) => {
        <$type as $crate::t3::answer::Answer>::read($crate::t3::answer::at($value, $place))
            .is_some()
    };
    (@field $value:ident, $field:ident, [$place:literal] [$($reader:expr)?]) => {
        answers!(@value $crate::t3::answer::at($value, $place), [$($reader)?])
    };
    (@field $value:ident, $field:ident, [] [$reader:expr]) => {
        answers!(@value $value, [$reader])
    };
    (@field $value:ident, $field:ident, [] []) => {{
        const { assert!($crate::t3::answer::is_one_word(stringify!($field))) };
        answers!(@value &$value[stringify!($field)], [])
    }};
    (@value $value:expr, []) => {
        $crate::t3::answer::Answer::of($value)
    };
    (@value $value:expr, [$reader:expr]) => {
        $crate::t3::answer::read_by($value, $reader)
    };
}

macro_rules! words {
    ($($name:ident),*) => {$(
        impl $crate::t3::answer::Answer for $name {
            fn of(value: &serde_json::Value) -> Self {
                Self::read(value).unwrap_or_default()
            }

            fn read(value: &serde_json::Value) -> Option<Self> {
                serde_json::from_value(value.clone()).ok()
            }
        }
    )*};
}

pub(crate) use {answers, words};

pub(crate) const fn is_one_word(field: &str) -> bool {
    let (bytes, mut at) = (field.as_bytes(), 0);
    while at < bytes.len() {
        if bytes[at] == b'_' {
            return false;
        }
        at += 1;
    }
    true
}

pub(crate) fn at<'a>(value: &'a Value, place: &str) -> &'a Value {
    place.split('.').fold(value, |value, key| &value[key])
}

pub(crate) fn read_by<T>(value: &Value, reader: impl FnOnce(&Value) -> T) -> T {
    reader(value)
}

pub(crate) fn each(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

pub(crate) fn text(value: &Value) -> String {
    String::of(value)
}

pub(crate) fn shown<T: From<String>>(value: &Value) -> T {
    text(value).into()
}

pub(crate) fn optional<T: From<String>>(value: &Value) -> Option<T> {
    value.as_str().map(|text| text.to_owned().into())
}

pub(crate) fn trimmed<T: From<String>>(value: &Value) -> Option<T> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| text.to_owned().into())
}

pub(crate) fn clean<T: From<String> + Default>(value: &Value) -> T {
    trimmed(value).unwrap_or_default()
}

pub(crate) fn filled(value: &Value) -> Option<String> {
    optional(value).filter(|text: &String| !text.is_empty())
}

pub(crate) fn names<T: From<String>>(named: &Value) -> Vec<T> {
    each(named).map(|item| shown(&item["name"])).collect()
}

pub(crate) fn logins<T: From<String>>(people: &Value) -> Vec<T> {
    each(people).map(|person| shown(&person["login"])).collect()
}

pub(crate) fn given(value: &Value) -> bool {
    !value.is_null()
}

pub(crate) fn unless_refused(value: &Value) -> bool {
    *value != false
}

pub(crate) fn later<T: Default>(_: &Value) -> T {
    T::default()
}
