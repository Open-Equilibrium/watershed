use super::names::{known, row};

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
    known(&format!("{prefix}{side}{rest}"))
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
    let plain = name.strip_prefix("-webkit-");
    let plain = plain.filter(|plain| row(plain).is_some_and(|row| row.flags.contains('p')));
    let name = plain.unwrap_or(name);
    match row(name) {
        Some(row) if row.kind == "alias" => row.words(),
        Some(row) => row.name,
        None => flowing(name).unwrap_or(name),
    }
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
        known(&name.replacen(from, to, 1))
    };
    swapped(&STANDING).or_else(|| swapped(&CROSSED))
}

pub fn mirrored(name: &str) -> Option<&'static str> {
    let other = match name.contains("left") {
        true => name.replacen("left", "right", 1),
        false => name.replacen("right", "left", 1),
    };
    known(&other)
}
