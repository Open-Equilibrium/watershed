use super::aliases::canonical;
use super::idle::is_idle;
use super::names::{all_names, known};

const SHORTHANDS: &[(&str, &str)] = &[
    (
        "font",
        "font-style font-weight font-stretch font-size font-size-kind line-height font-family font-variant-numeric font-variant-caps font-variant-ligatures font-variant-east-asian font-variant-emoji font-kerning font-optical-sizing font-feature-settings font-variation-settings",
    ),
    ("font-size", "font-size font-size-kind"),
    (
        "font-synthesis",
        "font-synthesis-weight font-synthesis-style font-synthesis-small-caps",
    ),
    (
        "font-variant",
        "font-variant-numeric font-variant-caps font-variant-ligatures font-variant-east-asian font-variant-emoji",
    ),
    ("list-style", "list-style-type list-style-position"),
    ("white-space", "white-space-collapse text-wrap-mode"),
    ("text-wrap", "text-wrap-mode text-wrap-style"),
    ("container", "container-name container-type"),
    (
        "-webkit-text-stroke",
        "-webkit-text-stroke-width -webkit-text-stroke-color",
    ),
    (
        "contain-intrinsic-size",
        "contain-intrinsic-width contain-intrinsic-height",
    ),
    (
        "mask",
        "mask-image mask-size mask-position mask-repeat mask-clip mask-origin mask-composite mask-mode",
    ),
    (
        "border-block",
        "border-top-width border-bottom-width border-top-style border-bottom-style border-top-color border-bottom-color",
    ),
    (
        "border-inline",
        "border-left-width border-right-width border-left-style border-right-style border-left-color border-right-color",
    ),
    ("border-block-width", "border-top-width border-bottom-width"),
    ("border-block-style", "border-top-style border-bottom-style"),
    ("border-block-color", "border-top-color border-bottom-color"),
    (
        "border-inline-width",
        "border-left-width border-right-width",
    ),
    (
        "border-inline-style",
        "border-left-style border-right-style",
    ),
    (
        "border-inline-color",
        "border-left-color border-right-color",
    ),
    (
        "grid",
        "grid-template-rows grid-template-columns grid-template-areas grid-auto-rows grid-auto-columns grid-auto-flow",
    ),
    ("background-position-x", "background-position"),
    ("background-position-y", "background-position"),
    ("mask-position-x", "mask-position"),
    ("mask-position-y", "mask-position"),
    ("marker", "marker-start marker-mid marker-end"),
    (
        "text-decoration",
        "text-decoration-line text-decoration-style text-decoration-color text-decoration-thickness",
    ),
    (
        "background",
        "background-color background-image background-size background-position background-repeat background-clip background-origin background-attachment",
    ),
    (
        "border",
        "border-top-width border-right-width border-bottom-width border-left-width border-top-style border-right-style border-bottom-style border-left-style border-top-color border-right-color border-bottom-color border-left-color border-image-source border-image-slice border-image-width border-image-outset border-image-repeat",
    ),
    (
        "border-image",
        "border-image-source border-image-slice border-image-width border-image-outset border-image-repeat",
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
    (
        "scroll-margin",
        "scroll-margin-top scroll-margin-right scroll-margin-bottom scroll-margin-left",
    ),
    (
        "scroll-margin-inline",
        "scroll-margin-left scroll-margin-right",
    ),
    (
        "scroll-margin-block",
        "scroll-margin-top scroll-margin-bottom",
    ),
    (
        "scroll-padding",
        "scroll-padding-top scroll-padding-right scroll-padding-bottom scroll-padding-left",
    ),
    (
        "scroll-padding-inline",
        "scroll-padding-left scroll-padding-right",
    ),
    (
        "scroll-padding-block",
        "scroll-padding-top scroll-padding-bottom",
    ),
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
        "animation-name animation-duration animation-timing-function animation-delay animation-iteration-count animation-direction animation-fill-mode animation-play-state animation-timeline animation-range-start animation-range-end",
    ),
    (
        "animation-range",
        "animation-range-start animation-range-end",
    ),
];

fn parts(name: &str) -> Option<&'static str> {
    let found = SHORTHANDS.iter().find(|(known, _)| *known == name)?;
    Some(found.1)
}

pub fn is_shorthand(name: &str) -> bool {
    let name = canonical(name);
    name == "all" || (parts(name).is_some() && !name.contains("-position-"))
}

pub fn longhands(name: &str) -> Option<Vec<&'static str>> {
    if name == "all" {
        return Some(
            all_names()
                .filter(|name| *name == "font-size" || parts(name).is_none())
                .collect(),
        );
    }
    let name = canonical(name);
    match parts(name) {
        Some(parts) => Some(parts.split(' ').collect()),
        None if is_idle(name) => Some(Vec::new()),
        None => Some(vec![known(name)?]),
    }
}
