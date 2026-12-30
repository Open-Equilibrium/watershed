use flutter_rust_bridge::frb;
use liquid_core::{AreaId, AutomationId, BlockId, FieldId, FolderId, OptionId, PageId, RowId};
use meta_harness_core::{ShownLines, ShownName, ShownText};

#[frb(rust2dart(dart_type = "String", dart_code = "{}"))]
pub fn encode_name(raw: ShownName) -> String {
    raw.spelled()
}

#[frb(dart2rust(dart_type = "String", dart_code = "{}"))]
pub fn decode_name(raw: String) -> ShownName {
    raw.into()
}

#[frb(rust2dart(dart_type = "String", dart_code = "{}"))]
pub fn encode_text(raw: ShownText) -> String {
    raw.spelled()
}

#[frb(dart2rust(dart_type = "String", dart_code = "{}"))]
pub fn decode_text(raw: String) -> ShownText {
    raw.into()
}

#[frb(rust2dart(dart_type = "String", dart_code = "{}"))]
pub fn encode_lines(raw: ShownLines) -> String {
    raw.spelled()
}

#[frb(dart2rust(dart_type = "String", dart_code = "{}"))]
pub fn decode_lines(raw: String) -> ShownLines {
    raw.into()
}

macro_rules! as_strings {
    ($($encode:ident $decode:ident $identity:ident),* $(,)?) => {$(
        #[frb(rust2dart(dart_type = "String", dart_code = "{}"))]
        pub fn $encode(raw: $identity) -> String {
            raw.to_string()
        }

        #[frb(dart2rust(dart_type = "String", dart_code = "{}"))]
        pub fn $decode(raw: String) -> $identity {
            $identity::parse(&raw).expect("the app returns identities as the core gave them")
        }
    )*};
}

as_strings! {
    encode_area decode_area AreaId,
    encode_automation decode_automation AutomationId,
    encode_block decode_block BlockId,
    encode_field decode_field FieldId,
    encode_folder decode_folder FolderId,
    encode_option decode_option OptionId,
    encode_page decode_page PageId,
    encode_row decode_row RowId,
}
