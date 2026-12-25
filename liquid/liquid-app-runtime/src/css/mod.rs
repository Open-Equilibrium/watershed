mod assets;
mod body;
mod cascade;
mod colour;
mod colour_space;
mod computed;
mod condition;
mod container;
mod controls;
mod copies;
mod counting;
mod elements;
mod faces;
mod font_face;
mod gliding;
mod imports;
mod installed;
mod layers;
mod letter;
mod media;
mod open;
mod opening;
pub mod parts;
pub mod places;
mod property;
mod registered;
mod script;
mod selector;
mod settling;
mod sheet;
mod shown;
mod smil;
mod styles;
mod svg;
mod tokens;
mod value;
mod variables;
mod work;

#[cfg(test)]
mod tests;

use serde_json::{Map, Value};

pub use assets::{WRITTEN, drawing, is_asset};
pub use body::part as part_body;
#[cfg(test)]
pub use cascade::style;
pub use cascade::{Surroundings, page, style_after, style_alone};
pub use gliding::Moves;
pub use imports::{Placed, imports, in_order};
pub use media::Screen;
pub use styles::Styles;
pub use svg::parse as parse_svg;
pub use work::Work;

pub fn inline(name: &str, text: &str) -> Result<Option<String>, String> {
    let mut scanner = tokens::Scanner::new(text);
    let tokens = scanner.until(&[';']).map_err(|error| error.message)?;
    let value = tokens::trimmed(&tokens);
    let ended = scanner.peek().map(|_| format!("{name}: {text} has a ;"));
    if let Some(problem) = ended.or_else(|| sheet::problem(name, value)) {
        return Ok(Some(sheet::skipped(&problem)));
    }
    sheet::check(name, value, &value::Context::default(), |_| {}).map(|()| None)
}

pub fn font(text: &str, styles: &Styles, screen: Screen) -> Option<Value> {
    let tokens = tokens::Scanner::new(text).until(&[]).ok()?;
    let mut props = property::Props::new();
    property::declare("font", &tokens, &value::Context::default(), &mut props).ok()?;
    let mut values: Map<String, Value> = props
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
    let wish = faces::Wish::of(|name| values.get(name));
    let ranks = styles.defined.open(screen).fonts;
    let (_, own) = styles.faces.find(values.get("font-family"), wish, &ranks);
    if let Some(own) = own {
        values.insert("font-faces".into(), own);
    }
    Some(Value::Object(values))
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
