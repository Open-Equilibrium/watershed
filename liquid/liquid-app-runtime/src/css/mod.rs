mod assets;
mod cascade;
mod colour;
mod colour_space;
mod computed;
mod controls;
mod elements;
mod faces;
mod font_face;
mod media;
mod parts;
mod property;
mod selector;
mod sheet;
mod styles;
mod svg;
mod tokens;
mod value;
mod variables;

#[cfg(test)]
mod tests;

pub use assets::{check as check_asset, is_asset};
pub use cascade::{Surroundings, style};
pub use styles::Styles;
pub use svg::parse as parse_svg;

pub fn inline(name: &str, text: &str) -> Result<(), String> {
    let tokens = tokens::Scanner::new(text)
        .until(&[';'])
        .map_err(|error| error.message)?;
    let value = tokens::trimmed(&tokens);
    sheet::check(name, value, &value::Context::default(), |_| {})
}

pub fn colour(text: &str, dark: bool) -> Option<u32> {
    let tokens = tokens::Scanner::new(text).until(&[]).ok()?;
    let [token] = tokens::trimmed(&tokens) else {
        return None;
    };
    let context = value::Context {
        dark,
        ..value::Context::default()
    };
    let rgba = colour::parse(token, &context).ok()?;
    let hex = colour::hex(rgba);
    let bits = u32::from_str_radix(&hex[1..], 16).ok()?;
    Some(bits.rotate_right(8))
}
