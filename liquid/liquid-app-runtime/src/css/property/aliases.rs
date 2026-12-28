use super::names::listed;

static PREFIXED: [&str; 83] = listed(
    "align-content align-items align-self animation animation-delay animation-direction animation-duration animation-fill-mode animation-iteration-count animation-name animation-play-state animation-timing-function appearance backface-visibility background-clip background-origin background-size border-bottom-left-radius border-bottom-right-radius border-image border-radius border-top-left-radius border-top-right-radius box-decoration-break box-shadow box-sizing clip-path column-count column-gap column-rule column-rule-color column-rule-style column-rule-width column-span column-width columns filter flex flex-basis flex-direction flex-flow flex-grow flex-shrink flex-wrap font-feature-settings hyphenate-character justify-content line-break mask mask-clip mask-composite mask-image mask-origin mask-position mask-position-x mask-position-y mask-repeat mask-size opacity order perspective perspective-origin print-color-adjust ruby-position shape-image-threshold shape-margin shape-outside text-emphasis text-emphasis-color text-emphasis-position text-emphasis-style text-orientation text-size-adjust transform transform-origin transform-style transition transition-delay transition-duration transition-property transition-timing-function user-select writing-mode",
);

const ALIASES: &[(&str, &str)] = &[
    ("word-wrap", "overflow-wrap"),
    ("font-width", "font-stretch"),
    ("grid-gap", "gap"),
    ("grid-row-gap", "row-gap"),
    ("grid-column-gap", "column-gap"),
    ("inline-size", "width"),
    ("block-size", "height"),
    ("min-inline-size", "min-width"),
    ("max-inline-size", "max-width"),
    ("min-block-size", "min-height"),
    ("max-block-size", "max-height"),
    ("overflow-inline", "overflow-x"),
    ("overflow-block", "overflow-y"),
    ("border-start-start-radius", "border-top-left-radius"),
    ("border-start-end-radius", "border-top-right-radius"),
    ("border-end-start-radius", "border-bottom-left-radius"),
    ("border-end-end-radius", "border-bottom-right-radius"),
    ("-webkit-logical-width", "width"),
    ("-webkit-logical-height", "height"),
    ("-webkit-min-logical-width", "min-width"),
    ("-webkit-min-logical-height", "min-height"),
    ("-webkit-max-logical-width", "max-width"),
    ("-webkit-max-logical-height", "max-height"),
    ("-webkit-column-break-after", "break-after"),
    ("-webkit-column-break-before", "break-before"),
    ("-webkit-column-break-inside", "break-inside"),
    ("page-break-after", "break-after"),
    ("page-break-before", "break-before"),
    ("page-break-inside", "break-inside"),
    ("scroll-snap-margin", "scroll-margin"),
];

const FLOWS: [(&str, &str); 4] = [
    ("block-start", "top"),
    ("block-end", "bottom"),
    ("inline-start", "left"),
    ("inline-end", "right"),
];

const OLD_FLOWS: [(&str, &str); 4] = [
    ("before", "top"),
    ("after", "bottom"),
    ("start", "left"),
    ("end", "right"),
];

fn sided(prefix: &str, side: &str, rest: &str) -> Option<&'static str> {
    super::names::known(&format!("{prefix}{side}{rest}"))
}

fn flowing(name: &str) -> Option<&'static str> {
    if let Some(old) = name.strip_prefix("-webkit-") {
        return OLD_FLOWS.iter().find_map(|(flow, side)| {
            ["margin-", "padding-", "border-"]
                .iter()
                .find_map(|prefix| {
                    let rest = old.strip_prefix(prefix)?.strip_prefix(flow)?;
                    sided(prefix, side, rest)
                })
        });
    }
    let prefixes = [
        "inset-",
        "margin-",
        "padding-",
        "border-",
        "scroll-margin-",
        "scroll-padding-",
    ];
    let prefix = prefixes
        .into_iter()
        .find(|prefix| name.starts_with(prefix))?;
    let (flow, side) = FLOWS
        .iter()
        .find(|(flow, _)| name[prefix.len()..].starts_with(flow))?;
    let rest = &name[prefix.len() + flow.len()..];
    match prefix {
        "inset-" if rest.is_empty() => sided("", side, ""),
        "inset-" => None,
        _ => sided(prefix, side, rest),
    }
}

pub fn canonical(name: &str) -> &str {
    let name = match name.strip_prefix("-webkit-") {
        Some(rest) if PREFIXED.contains(&rest) => rest,
        _ => name,
    };
    let known = ALIASES.iter().find(|(alias, _)| *alias == name);
    known
        .map(|(_, known)| *known)
        .or_else(|| flowing(name))
        .unwrap_or(name)
}

pub fn is_inline_flow(name: &str) -> bool {
    let halves = ["-start-start-", "-start-end-", "-end-start-", "-end-end-"];
    name.contains("inline-start")
        || name.contains("inline-end")
        || matches!(
            name,
            "margin-inline"
                | "padding-inline"
                | "inset-inline"
                | "scroll-margin-inline"
                | "scroll-padding-inline"
        )
        || halves.iter().any(|corner| name.contains(corner))
        || matches!(
            name,
            "border-inline" | "border-inline-width" | "border-inline-style" | "border-inline-color"
        )
        || name.strip_prefix("-webkit-").is_some_and(|old| {
            old.ends_with("-start")
                || old.ends_with("-end")
                || old.contains("-start-")
                || old.contains("-end-")
        })
}

pub fn is_flow(name: &str) -> bool {
    let sized = [
        "inline-size",
        "block-size",
        "logical-width",
        "logical-height",
    ];
    is_inline_flow(name)
        || name.contains("-block-")
        || name.ends_with("-block")
        || matches!(name, "overflow-inline" | "overflow-block")
        || sized.iter().any(|size| name.ends_with(size))
        || (name.strip_prefix("-webkit-"))
            .is_some_and(|old| old.contains("-before") || old.contains("-after"))
}

const STANDING: [(&str, &str); 8] = [
    ("top-left", "top-right"),
    ("top-right", "bottom-right"),
    ("bottom-right", "bottom-left"),
    ("bottom-left", "top-left"),
    ("top", "right"),
    ("right", "bottom"),
    ("bottom", "left"),
    ("left", "top"),
];

const CROSSED: [(&str, &str); 4] = [
    ("width", "height"),
    ("height", "width"),
    ("overflow-x", "overflow-y"),
    ("overflow-y", "overflow-x"),
];

pub fn standing(name: &str) -> Option<&'static str> {
    let swapped = |pairs: &[(&str, &str)]| {
        let (from, to) = pairs.iter().find(|(from, _)| name.contains(from))?;
        super::names::known(&name.replacen(from, to, 1))
    };
    swapped(&STANDING).or_else(|| swapped(&CROSSED))
}

pub fn mirrored(name: &str) -> Option<&'static str> {
    let other = match name.contains("left") {
        true => name.replacen("left", "right", 1),
        false => name.replacen("right", "left", 1),
    };
    super::names::known(&other)
}
