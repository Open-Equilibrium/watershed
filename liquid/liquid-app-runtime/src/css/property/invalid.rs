use super::aliases::canonical;
use super::names::{NEGATIVE, PERCENT, Row, row};
use super::shorthand::longhands;
use super::{MISPLACED, MISSING, Props, declare_known};
use crate::css::colour;
use crate::css::tokens::{Token, trimmed};
use crate::css::value::{Context, NO_COLOUR, UNWRITTEN};

const UNITS: &str = "px em rem ex rex ch rch cap rcap ic ric lh rlh vw svw lvw dvw vh svh lvh dvh vi svi lvi dvi vb svb lvb dvb vmin svmin lvmin dvmin vmax svmax lvmax dvmax cqw cqh cqi cqb cqmin cqmax cm mm q in pt pc deg grad rad turn s ms dpi dpcm dppx x fr";

const OPEN: &str = "var env attr if inherit random sibling-count sibling-index";
const FUNCTIONS: &str = "-webkit-gradient -webkit-linear-gradient -webkit-radial-gradient -webkit-repeating-linear-gradient -webkit-repeating-radial-gradient -webkit-image-set -webkit-cross-fade abs acos anchor anchor-size asin atan atan2 attr blur brightness calc calc-size circle clamp color color-mix conic-gradient contrast contrast-color cos counter counters cross-fade cubic-bezier drop-shadow element ellipse env exp fit-content format from grayscale hsl hsla hue-rotate hwb hypot if image image-set inherit inset invert lab layer lch light-dark linear linear-gradient local log matrix matrix3d max min minmax mod oklab oklch opacity paint palette-mix path perspective polygon pow progress radial-gradient random ray rect rem repeat repeating-conic-gradient repeating-linear-gradient repeating-radial-gradient rgb rgba rotate rotate3d rotatex rotatey rotatez round saturate scale scale3d scalex scaley scalez scroll sepia shape sibling-count sibling-index sign sin skew skewx skewy sqrt src steps style stylistic styleset character-variant ornaments annotation superellipse swash symbols tan tech to translate translate3d translatex translatey translatez type var view xywh";

const UNBUILT_FAMILIES: [&str; 6] = [
    "column-rule-",
    "corner-",
    "row-rule-",
    "rule-",
    "timeline-trigger",
    "-webkit-mask-box-image-",
];

const WHOLE: [&str; 6] = [
    "z-index",
    "order",
    "column-count",
    "orphans",
    "widows",
    "-webkit-line-clamp",
];

fn among(list: &str, word: &str) -> bool {
    list.split(' ').any(|known| known == word)
}

pub fn is_invalid(name: &str, value: &[Token]) -> bool {
    let is_loose = matches!(name, "-webkit-perspective" | "text-decoration-thickness");
    let (name, value) = (canonical(name), trimmed(value));
    if value.is_empty() || !is_known(name) {
        return true;
    }
    if value.iter().any(is_garbled) {
        return true;
    }
    if value.iter().any(is_open) {
        return false;
    }
    if name.starts_with("font-variant") {
        return is_misread(name, value);
    }
    let Some(row) = row(name) else {
        return is_misread(name, value);
    };
    let is_wrong = match row.kind {
        "word" => is_no_keyword(row, value),
        _ if is_loose => return false,
        kind if kind.starts_with("length") => is_no_length(row, value),
        "colour" => is_no_colour(name, value),
        "number" => is_no_number(name, value),
        "ignored" | "only" | "unbuilt" => false,
        _ => is_stray(row, value),
    };
    is_wrong || is_misread(name, value)
}

fn is_stray(row: &Row, value: &[Token]) -> bool {
    let united = row.flags.contains('u');
    let padded = row.name.starts_with("padding");
    value.iter().any(|token| match token {
        Token::Ident(word) => {
            let word = word.to_ascii_lowercase();
            padded || row.words.is_some_and(|words| !among(words, &word))
        }
        Token::Number(number) => united && *number != 0.0,
        Token::Dimension(length, _) | Token::Percent(length) => padded && *length < 0.0,
        _ => false,
    })
}

fn is_misread(name: &str, value: &[Token]) -> bool {
    let read = declare_known(name, value, &Context::default(), &mut Props::new());
    let ends = [MISPLACED, MISSING, UNWRITTEN, NO_COLOUR];
    read.is_err_and(|message| ends.iter().any(|end| message.ends_with(end)))
}

fn is_known(name: &str) -> bool {
    longhands(name).is_some()
        || name.starts_with("mask-position-")
        || row(name).is_some_and(|row| row.kind == "unbuilt")
        || UNBUILT_FAMILIES
            .iter()
            .any(|family| name.starts_with(family))
}

fn is_open(token: &Token) -> bool {
    match token {
        Token::Function(name, inner) => {
            among(OPEN, &name.to_ascii_lowercase()) || inner.iter().any(is_open)
        }
        Token::Group(_, inner) => inner.iter().any(is_open),
        _ => false,
    }
}

fn is_garbled(token: &Token) -> bool {
    match token {
        Token::Hash(digits) => colour::from_hex(digits).is_none(),
        Token::Dimension(_, unit) => !among(UNITS, unit),
        Token::Function(name, inner) => {
            !among(FUNCTIONS, &name.to_ascii_lowercase()) || inner.iter().any(is_garbled)
        }
        Token::Group(_, inner) => inner.iter().any(is_garbled),
        Token::Delim('!') => true,
        _ => false,
    }
}

fn is_no_keyword(row: &Row, value: &[Token]) -> bool {
    let name = row.name;
    if name == "text-overflow" && value.iter().any(|token| matches!(token, Token::Text(_))) {
        return false;
    }
    let is_wrong = |token: &Token| match token {
        Token::Ident(word) => {
            let word = word.to_ascii_lowercase();
            !among(row.words(), &word) && !among(row.more, &word)
        }
        Token::Space => false,
        _ => true,
    };
    !matches!(name, "list-style-type" | "color-scheme") && value.iter().any(is_wrong)
}

fn is_no_length(row: &Row, value: &[Token]) -> bool {
    let [token] = value else {
        return true;
    };
    let allowed = row.words();
    let is_below = |size: &f64| row.sizes() & NEGATIVE == 0 && *size < 0.0;
    match token {
        Token::Ident(word) => {
            let word = word.to_ascii_lowercase();
            let sized = word.starts_with("-webkit-") && word.ends_with("-content");
            let sized = sized && allowed.contains("min-content");
            !among(allowed, &word) && !sized
        }
        Token::Number(number) => *number != 0.0,
        Token::Percent(share) => row.sizes() & PERCENT == 0 || is_below(share),
        Token::Dimension(length, _) => is_below(length),
        Token::Function(..) | Token::Group(..) => false,
        _ => true,
    }
}

fn is_no_colour(name: &str, value: &[Token]) -> bool {
    match value {
        [Token::Ident(word)] => {
            let word = word.to_ascii_lowercase();
            let more = match name {
                "fill" | "stroke" => "none context-fill context-stroke",
                "caret-color" | "accent-color" => "auto",
                _ => "currentcolor",
            };
            let kept = among("-webkit-link -webkit-activelink", &word) || among(more, &word);
            !kept && colour::parse(&Token::Ident(word), &Context::default()).is_err()
        }
        [Token::Number(_) | Token::Percent(_) | Token::Dimension(..)] => true,
        [_] => false,
        _ => !matches!(
            name,
            "fill" | "stroke" | "caret-color" | "column-rule-color"
        ),
    }
}

fn is_no_number(name: &str, value: &[Token]) -> bool {
    let [token] = value else {
        return true;
    };
    let whole = WHOLE.contains(&name);
    match token {
        Token::Ident(word) => match name {
            "z-index" | "column-count" => word != "auto",
            "line-clamp" | "-webkit-line-clamp" => !matches!(word.as_str(), "auto" | "none"),
            _ => true,
        },
        Token::Number(number) => {
            let least = match name {
                "column-count" | "orphans" | "widows" | "-webkit-line-clamp" => 1.0,
                "flex-grow" | "flex-shrink" | "stroke-miterlimit" => 0.0,
                _ => f64::MIN,
            };
            *number < least || (whole && number.fract() != 0.0)
        }
        Token::Percent(_) => whole || !name.ends_with("opacity"),
        Token::Function(..) | Token::Group(..) => false,
        _ => true,
    }
}
