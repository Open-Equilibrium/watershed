use std::fmt::Display;

use serde::ser::{self, Serialize};

use crate::formula::Formula;
use crate::{AttachmentId, PAGE_LINK, SOURCE_LINK, id};

pub(crate) fn references(value: &impl Serialize) -> Vec<String> {
    named(value, Wanted::Ids)
}

pub(crate) fn attachments(value: &impl Serialize) -> Vec<AttachmentId> {
    let found = named(value, Wanted::Attachments);
    found
        .iter()
        .filter_map(|id| AttachmentId::parse(id))
        .collect()
}

fn named(value: &impl Serialize, wanted: Wanted) -> Vec<String> {
    let mut found = Vec::new();
    let read = value.serialize(Reader {
        found: &mut found,
        wanted,
        text: Text::Free,
    });
    debug_assert!(read.is_ok());
    found
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanted {
    Ids,
    Attachments,
}

#[derive(Clone, Copy)]
enum Text {
    Free,
    Id,
    Formula,
    Link,
}

struct Reader<'a> {
    found: &'a mut Vec<String>,
    wanted: Wanted,
    text: Text,
}

impl Reader<'_> {
    fn read(&mut self, text: Text, value: &(impl Serialize + ?Sized)) -> Result<(), Unread> {
        value.serialize(Reader {
            found: self.found,
            wanted: self.wanted,
            text,
        })
    }

    fn field(&mut self, key: &str, value: &(impl Serialize + ?Sized)) -> Result<(), Unread> {
        let text = match key {
            "formula" if self.wanted == Wanted::Ids => Text::Formula,
            _ => Text::Free,
        };
        self.read(text, value)
    }
}

#[derive(Debug)]
struct Unread;

impl Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a value without references")
    }
}

impl std::error::Error for Unread {}

impl ser::Error for Unread {
    fn custom<T: Display>(_: T) -> Self {
        Self
    }
}

macro_rules! plain {
    ($($name:ident: $kind:ty),* $(,)?) => {$(
        fn $name(self, _: $kind) -> Result<(), Unread> {
            Ok(())
        }
    )*};
}

macro_rules! items {
    ($($kind:ident::$name:ident),* $(,)?) => {$(
        impl ser::$kind for Reader<'_> {
            type Ok = ();
            type Error = Unread;

            fn $name<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unread> {
                self.read(Text::Free, value)
            }

            fn end(self) -> Result<(), Unread> {
                Ok(())
            }
        }
    )*};
}

macro_rules! fields {
    ($($kind:ident),* $(,)?) => {$(
        impl ser::$kind for Reader<'_> {
            type Ok = ();
            type Error = Unread;

            fn serialize_field<T: Serialize + ?Sized>(
                &mut self,
                key: &'static str,
                value: &T,
            ) -> Result<(), Unread> {
                self.field(key, value)
            }

            fn end(self) -> Result<(), Unread> {
                Ok(())
            }
        }
    )*};
}

items! {
    SerializeSeq::serialize_element,
    SerializeTuple::serialize_element,
    SerializeTupleStruct::serialize_field,
    SerializeTupleVariant::serialize_field,
}
fields!(SerializeStruct, SerializeStructVariant);

impl ser::SerializeMap for Reader<'_> {
    type Ok = ();
    type Error = Unread;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Unread> {
        self.read(Text::Free, key)
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Unread> {
        self.read(Text::Free, value)
    }

    fn end(self) -> Result<(), Unread> {
        Ok(())
    }
}

impl ser::Serializer for Reader<'_> {
    type Ok = ();
    type Error = Unread;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    plain! {
        serialize_bool: bool,
        serialize_i8: i8,
        serialize_i16: i16,
        serialize_i32: i32,
        serialize_i64: i64,
        serialize_u8: u8,
        serialize_u16: u16,
        serialize_u32: u32,
        serialize_u64: u64,
        serialize_f32: f32,
        serialize_f64: f64,
        serialize_char: char,
        serialize_bytes: &[u8],
        serialize_unit_struct: &'static str,
    }

    fn serialize_str(self, text: &str) -> Result<(), Unread> {
        match self.text {
            Text::Free => {}
            Text::Id => self.found.push(text.to_owned()),
            Text::Formula => {
                if let Ok(formula) = Formula::parse(text) {
                    let ids = formula.references().flat_map(|reference| reference.ids());
                    self.found.extend(ids.cloned());
                }
            }
            Text::Link => {
                let target = [PAGE_LINK, SOURCE_LINK]
                    .iter()
                    .find_map(|scheme| text.strip_prefix(scheme));
                let ids = target.into_iter().flat_map(|target| target.split('/'));
                self.found.extend(ids.map(str::to_owned));
            }
        }
        Ok(())
    }

    fn serialize_none(self) -> Result<(), Unread> {
        Ok(())
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<(), Unread> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), Unread> {
        Ok(())
    }

    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<(), Unread> {
        Ok(())
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        mut self,
        name: &'static str,
        value: &T,
    ) -> Result<(), Unread> {
        let known = match self.wanted {
            Wanted::Ids => id::KINDS.contains(&name),
            Wanted::Attachments => name == "AttachmentId",
        };
        let text = if known { Text::Id } else { Text::Free };
        self.read(text, value)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        mut self,
        name: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), Unread> {
        let text = match (name, variant) {
            ("TextMark", "Link") if self.wanted == Wanted::Ids => Text::Link,
            _ => Text::Free,
        };
        self.read(text, value)
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Self, Unread> {
        Ok(self)
    }

    fn serialize_tuple(self, _: usize) -> Result<Self, Unread> {
        Ok(self)
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, Unread> {
        Ok(self)
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, Unread> {
        Ok(self)
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self, Unread> {
        Ok(self)
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, Unread> {
        Ok(self)
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, Unread> {
        Ok(self)
    }
}
