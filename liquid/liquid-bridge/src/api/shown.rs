use flutter_rust_bridge::frb;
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
