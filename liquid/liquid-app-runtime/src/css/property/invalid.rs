use super::aliases::canonical;
use super::names::{COLOURS, KEYWORDS, LENGTHS, NEGATIVE, NUMBERS, PERCENT};
use super::shorthand::longhands;
use crate::css::colour;
use crate::css::tokens::{Token, trimmed};
use crate::css::value::Context;

const UNITS: &str = "px em rem ex rex ch rch cap rcap ic ric lh rlh vw svw lvw dvw vh svh lvh dvh vi svi lvi dvi vb svb lvb dvb vmin svmin lvmin dvmin vmax svmax lvmax dvmax cqw cqh cqi cqb cqmin cqmax cm mm q in pt pc deg grad rad turn s ms dpi dpcm dppx x fr";

const OPEN: &str = "var env attr if inherit random sibling-count sibling-index";
const FUNCTIONS: &str = "-webkit-gradient -webkit-linear-gradient -webkit-radial-gradient -webkit-repeating-linear-gradient -webkit-repeating-radial-gradient -webkit-image-set -webkit-cross-fade abs acos anchor anchor-size asin atan atan2 attr blur brightness calc calc-size circle clamp color color-mix conic-gradient contrast contrast-color cos counter counters cross-fade cubic-bezier drop-shadow element ellipse env exp fit-content format from grayscale hsl hsla hue-rotate hwb hypot if image image-set inherit inset invert lab layer lch light-dark linear linear-gradient local log matrix matrix3d max min minmax mod oklab oklch opacity paint palette-mix path perspective polygon pow progress radial-gradient random ray rect rem repeat repeating-conic-gradient repeating-linear-gradient repeating-radial-gradient rgb rgba rotate rotate3d rotatex rotatey rotatez round saturate scale scale3d scalex scaley scalez scroll sepia shape sibling-count sibling-index sign sin skew skewx skewy sqrt src steps style stylistic styleset character-variant ornaments annotation superellipse swash symbols tan tech to translate translate3d translatex translatey translatez type url var view xywh";

const UNBUILT: &str = "color-interpolation-filters corner size column-height column-wrap contain-intrinsic-block-size contain-intrinsic-inline-size empty-cells flex-line-count interactivity margin-trim overflow-clip-margin -webkit-border-horizontal-spacing -webkit-border-vertical-spacing -webkit-perspective-origin-x -webkit-perspective-origin-y -webkit-text-combine -webkit-text-decorations-in-effect -webkit-transform-origin-x -webkit-transform-origin-y -webkit-transform-origin-z";
const UNBUILT_FAMILIES: [&str; 6] = [
    "column-rule-",
    "corner-",
    "row-rule-",
    "rule-",
    "timeline-trigger",
    "-webkit-mask-box-image-",
];

const UNBUILT_WORDS: &[(&str, &str)] = &[
    (
        "display",
        "-webkit-flex -webkit-inline-flex flow math ruby ruby-text",
    ),
    ("break-before", "always recto verso"),
    ("break-after", "always recto verso"),
    ("flex-wrap", "balance"),
    ("justify-content", "flow-start flow-end safe unsafe"),
    (
        "align-content",
        "flow-start flow-end safe unsafe first last anchor-center",
    ),
    (
        "align-items",
        "flow-start flow-end safe unsafe first last anchor-center",
    ),
    (
        "justify-items",
        "flow-start flow-end safe unsafe first last anchor-center",
    ),
    (
        "align-self",
        "flow-start flow-end safe unsafe first last anchor-center",
    ),
    (
        "justify-self",
        "flow-start flow-end safe unsafe first last anchor-center",
    ),
    (
        "text-align",
        "-webkit-auto -webkit-center -webkit-left -webkit-match-parent -webkit-right",
    ),
    ("text-transform", "math-auto"),
    ("text-decoration-line", "grammar-error spelling-error"),
    ("white-space-collapse", "break-spaces"),
    ("word-break", "auto-phrase"),
    ("line-break", "anywhere loose"),
    ("visibility", "collapse"),
    (
        "pointer-events",
        "all bounding-box fill painted stroke visible visiblefill visiblepainted visiblestroke",
    ),
    (
        "writing-mode",
        "lr lr-tb rl rl-tb sideways-lr sideways-rl tb tb-rl",
    ),
    ("text-orientation", "sideways sideways-right"),
    (
        "unicode-bidi",
        "-webkit-isolate -webkit-isolate-override -webkit-plaintext bidi-override isolate-override",
    ),
    ("transform-box", "border-box stroke-box"),
    ("resize", "auto block inline"),
    (
        "appearance",
        "base-select button checkbox listbox menulist menulist-button meter progress-bar radio searchfield slider-vertical textfield textarea",
    ),
];

const EASES: &str = "linear ease ease-in ease-out ease-in-out step-start step-end";
const PLACES: &str = "normal auto anchor-center start end self-start self-end flex-start flex-end left right center baseline first last safe unsafe stretch space-between space-around space-evenly";
const WORDED: &[(&str, &str)] = &[
    ("overflow", "visible hidden clip auto scroll overlay"),
    (
        "white-space",
        "normal nowrap pre pre-wrap pre-line break-spaces collapse preserve preserve-breaks preserve-spaces wrap discard discard-before discard-after discard-inner none",
    ),
    ("transform", "none"),
    ("rotate", "none x y z"),
    ("scale", "none"),
    ("translate", "none"),
    ("filter", "none"),
    ("backdrop-filter", "none"),
    ("background-image", "none"),
    ("mask-image", "none"),
    (
        "clip-path",
        "none border-box padding-box content-box margin-box fill-box stroke-box view-box",
    ),
    ("font-style", "normal italic oblique"),
    ("font-weight", "normal bold bolder lighter"),
    (
        "font-size",
        "xx-small x-small small medium large x-large xx-large xxx-large smaller larger math",
    ),
    ("line-height", "normal"),
    ("aspect-ratio", "auto"),
    (
        "background-clip",
        "border-box padding-box content-box text border-area",
    ),
    (
        "background-repeat",
        "repeat repeat-x repeat-y no-repeat space round",
    ),
    ("background-size", "auto cover contain"),
    ("background-position", "left right top bottom center"),
    ("text-wrap", "wrap nowrap auto balance stable pretty"),
    (
        "vertical-align",
        "baseline sub super top text-top middle bottom text-bottom -webkit-baseline-middle",
    ),
    (
        "border-style",
        "none hidden solid dashed dotted double groove ridge inset outset",
    ),
    ("animation-timing-function", EASES),
    ("transition-timing-function", EASES),
    ("animation-iteration-count", "infinite"),
    ("animation-fill-mode", "none forwards backwards both"),
    (
        "animation-direction",
        "normal reverse alternate alternate-reverse",
    ),
    ("animation-play-state", "running paused"),
    ("place-items", PLACES),
    ("place-content", PLACES),
    ("place-self", PLACES),
    (
        "touch-action",
        "auto none manipulation pan-x pan-y pan-left pan-right pan-up pan-down pinch-zoom",
    ),
    (
        "flex",
        "none auto content min-content max-content fit-content stretch -webkit-fill-available",
    ),
    ("margin", "auto"),
    ("inset", "auto"),
    ("gap", "normal"),
    ("border-radius", ""),
    ("transition-duration", ""),
    ("transition-delay", ""),
    ("animation-delay", ""),
    ("animation-duration", "auto"),
    ("tab-size", ""),
];

const RIVALS: &[&str] = &[
    "lining-nums oldstyle-nums",
    "proportional-nums tabular-nums",
    "diagonal-fractions stacked-fractions",
    "common-ligatures no-common-ligatures",
    "discretionary-ligatures no-discretionary-ligatures",
    "historical-ligatures no-historical-ligatures",
    "contextual no-contextual",
    "full-width proportional-width",
];

const UNITED: &str = "margin padding inset gap border-radius border-top-left-radius border-top-right-radius border-bottom-right-radius border-bottom-left-radius border-spacing border-width border border-top border-right border-bottom border-left outline font-size margin-inline margin-block padding-inline padding-block inset-inline inset-block border-inline border-block border-inline-width border-block-width transform-origin perspective-origin object-position background-position background-size box-shadow text-shadow background mask";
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
        let is_of =
            |token: &Token, group: &str| matches!(token, Token::Ident(word) if among(group, word));
        let rival = |group: &&str| value.iter().filter(|token| is_of(token, group)).count() > 1;
        return RIVALS.iter().any(rival);
    }
    if let Some((_, allowed)) = KEYWORDS.iter().find(|(known, _)| *known == name) {
        return is_no_keyword(name, value, allowed);
    }
    if is_loose {
        return false;
    }
    if let Some((_, flags, allowed)) = LENGTHS.iter().find(|(known, ..)| *known == name) {
        return is_no_length(value, *flags, allowed);
    }
    if COLOURS.contains(&name) {
        return is_no_colour(name, value);
    }
    if NUMBERS.iter().any(|(known, ..)| *known == name) {
        return is_no_number(name, value);
    }
    let worded = WORDED.iter().find(|(known, _)| *known == name);
    if let Some((_, words)) = worded
        && value.iter().any(
            |token| matches!(token, Token::Ident(word) if !among(words, &word.to_ascii_lowercase())),
        )
    {
        return true;
    }
    let padded = name.starts_with("padding");
    among(UNITED, name)
        && value.iter().any(|token| match token {
            Token::Number(number) => *number != 0.0,
            Token::Ident(_) => padded,
            Token::Dimension(length, _) | Token::Percent(length) => padded && *length < 0.0,
            _ => false,
        })
}

fn is_known(name: &str) -> bool {
    longhands(name).is_some()
        || name.starts_with("mask-position-")
        || among(UNBUILT, name)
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

fn is_no_keyword(name: &str, value: &[Token], allowed: &str) -> bool {
    if name == "text-overflow" && value.iter().any(|token| matches!(token, Token::Text(_))) {
        return false;
    }
    let unbuilt = UNBUILT_WORDS.iter().find(|(known, _)| *known == name);
    let is_wrong = |token: &Token| match token {
        Token::Ident(word) => {
            let word = word.to_ascii_lowercase();
            !among(allowed, &word) && !unbuilt.is_some_and(|(_, words)| among(words, &word))
        }
        Token::Space => false,
        _ => true,
    };
    !matches!(name, "list-style-type" | "color-scheme") && value.iter().any(is_wrong)
}

fn is_no_length(value: &[Token], flags: u8, allowed: &str) -> bool {
    let [token] = value else {
        return true;
    };
    match token {
        Token::Ident(word) => {
            let word = word.to_ascii_lowercase();
            let sized = word.starts_with("-webkit-") && word.ends_with("-content");
            let sized = sized && allowed.contains("min-content");
            !among(allowed, &word) && !sized
        }
        Token::Number(number) => *number != 0.0,
        Token::Percent(share) => flags & PERCENT == 0 || (flags & NEGATIVE == 0 && *share < 0.0),
        Token::Dimension(length, _) => flags & NEGATIVE == 0 && *length < 0.0,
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
