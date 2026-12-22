use super::names::{all_names, canonical, known};

const SHORTHANDS: &[(&str, &str)] = &[
    (
        "font",
        "font-style font-weight font-size line-height font-family font-variant-numeric font-variant-caps font-feature-settings font-variation-settings",
    ),
    ("font-variant", "font-variant-numeric font-variant-caps"),
    ("list-style", "list-style-type list-style-position"),
    ("marker", "marker-start marker-mid marker-end"),
    (
        "text-decoration",
        "text-decoration-line text-decoration-style text-decoration-color text-decoration-thickness",
    ),
    (
        "background",
        "background-color background-image background-size background-position background-repeat background-clip",
    ),
    (
        "border",
        "border-top-width border-right-width border-bottom-width border-left-width border-top-style border-right-style border-bottom-style border-left-style border-top-color border-right-color border-bottom-color border-left-color",
    ),
    (
        "border-width",
        "border-top-width border-right-width border-bottom-width border-left-width",
    ),
    (
        "border-style",
        "border-top-style border-right-style border-bottom-style border-left-style",
    ),
    (
        "border-color",
        "border-top-color border-right-color border-bottom-color border-left-color",
    ),
    (
        "border-top",
        "border-top-width border-top-style border-top-color",
    ),
    (
        "border-right",
        "border-right-width border-right-style border-right-color",
    ),
    (
        "border-bottom",
        "border-bottom-width border-bottom-style border-bottom-color",
    ),
    (
        "border-left",
        "border-left-width border-left-style border-left-color",
    ),
    (
        "border-radius",
        "border-top-left-radius border-top-right-radius border-bottom-right-radius border-bottom-left-radius",
    ),
    ("outline", "outline-width outline-style outline-color"),
    (
        "margin",
        "margin-top margin-right margin-bottom margin-left",
    ),
    ("margin-inline", "margin-left margin-right"),
    ("margin-block", "margin-top margin-bottom"),
    (
        "padding",
        "padding-top padding-right padding-bottom padding-left",
    ),
    ("padding-inline", "padding-left padding-right"),
    ("padding-block", "padding-top padding-bottom"),
    ("inset", "top right bottom left"),
    ("inset-inline", "left right"),
    ("inset-block", "top bottom"),
    ("gap", "row-gap column-gap"),
    ("columns", "column-width column-count"),
    (
        "column-rule",
        "column-rule-width column-rule-style column-rule-color",
    ),
    ("overflow", "overflow-x overflow-y"),
    ("flex", "flex-grow flex-shrink flex-basis"),
    ("flex-flow", "flex-direction flex-wrap"),
    ("place-items", "align-items justify-items"),
    ("place-content", "align-content justify-content"),
    ("place-self", "align-self justify-self"),
    (
        "grid-template",
        "grid-template-rows grid-template-columns grid-template-areas",
    ),
    ("grid-row", "grid-row-start grid-row-end"),
    ("grid-column", "grid-column-start grid-column-end"),
    (
        "grid-area",
        "grid-row-start grid-column-start grid-row-end grid-column-end",
    ),
    (
        "transition",
        "transition-property transition-duration transition-timing-function transition-delay",
    ),
    (
        "animation",
        "animation-name animation-duration animation-timing-function animation-delay animation-iteration-count animation-direction animation-fill-mode animation-play-state",
    ),
];

fn parts(name: &str) -> Option<&'static str> {
    let found = SHORTHANDS.iter().find(|(known, _)| *known == name)?;
    Some(found.1)
}

pub fn is_shorthand(name: &str) -> bool {
    name == "all" || parts(canonical(name)).is_some()
}

pub fn longhands(name: &str) -> Option<Vec<&'static str>> {
    if name == "all" {
        return Some(all_names().filter(|name| parts(name).is_none()).collect());
    }
    let name = canonical(name);
    match parts(name) {
        Some(parts) => Some(parts.split(' ').collect()),
        None => Some(vec![known(name)?]),
    }
}
