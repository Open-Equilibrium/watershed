pub const PERCENT: u8 = 1;
pub const NEGATIVE: u8 = 2;

pub const INHERITED: &[&str] = &[
    "color",
    "font-family",
    "font-size",
    "font-style",
    "font-weight",
    "font-variant-numeric",
    "font-variant-caps",
    "font-feature-settings",
    "font-variation-settings",
    "line-height",
    "letter-spacing",
    "word-spacing",
    "text-align",
    "text-transform",
    "text-shadow",
    "white-space",
    "overflow-wrap",
    "word-break",
    "visibility",
    "cursor",
    "pointer-events",
    "list-style-type",
    "caret-color",
    "accent-color",
    "fill",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-dasharray",
    "stroke-dashoffset",
    "fill-opacity",
    "stroke-opacity",
    "fill-rule",
    "text-anchor",
];

pub const KEYWORDS: &[(&str, &str)] = &[
    (
        "display",
        "none block inline inline-block flex inline-flex grid inline-grid flow-root contents list-item",
    ),
    ("position", "static relative absolute fixed sticky"),
    ("box-sizing", "content-box border-box"),
    ("overflow-x", "visible hidden clip auto scroll"),
    ("overflow-y", "visible hidden clip auto scroll"),
    ("flex-direction", "row row-reverse column column-reverse"),
    ("flex-wrap", "nowrap wrap wrap-reverse"),
    (
        "justify-content",
        "normal start end left right flex-start flex-end center stretch space-between space-around space-evenly",
    ),
    (
        "align-content",
        "normal start end flex-start flex-end center stretch space-between space-around space-evenly",
    ),
    (
        "align-items",
        "normal start end self-start self-end flex-start flex-end center baseline stretch",
    ),
    (
        "justify-items",
        "normal start end left right self-start self-end flex-start flex-end center baseline stretch",
    ),
    (
        "align-self",
        "auto normal start end self-start self-end flex-start flex-end center baseline stretch",
    ),
    (
        "justify-self",
        "auto normal start end left right self-start self-end flex-start flex-end center baseline stretch",
    ),
    ("border-top-style", "none hidden solid dashed dotted double"),
    (
        "border-right-style",
        "none hidden solid dashed dotted double",
    ),
    (
        "border-bottom-style",
        "none hidden solid dashed dotted double",
    ),
    (
        "border-left-style",
        "none hidden solid dashed dotted double",
    ),
    ("outline-style", "none solid dashed dotted double auto"),
    ("font-style", "normal italic oblique"),
    (
        "font-variant-numeric",
        "normal tabular-nums lining-nums oldstyle-nums proportional-nums slashed-zero",
    ),
    ("font-variant-caps", "normal small-caps"),
    ("text-align", "start end left right center justify"),
    ("text-transform", "none uppercase lowercase capitalize"),
    (
        "text-decoration-line",
        "none underline overline line-through",
    ),
    ("text-decoration-style", "solid double dotted dashed wavy"),
    ("text-overflow", "clip ellipsis"),
    ("white-space", "normal nowrap pre pre-wrap pre-line"),
    ("overflow-wrap", "normal break-word anywhere"),
    ("word-break", "normal break-word break-all"),
    ("visibility", "visible hidden"),
    ("pointer-events", "auto none"),
    (
        "cursor",
        "auto default pointer text move grab grabbing crosshair not-allowed wait progress help zoom-in zoom-out none ew-resize ns-resize col-resize row-resize",
    ),
    ("list-style-type", "none disc circle square decimal"),
    ("object-fit", "fill contain cover none scale-down"),
    (
        "mix-blend-mode",
        "normal multiply screen overlay darken lighten color-dodge color-burn hard-light soft-light difference exclusion hue saturation color luminosity plus-lighter",
    ),
    ("isolation", "auto isolate"),
    ("transform-style", "flat preserve-3d"),
    ("backface-visibility", "visible hidden"),
    ("scrollbar-width", "auto thin none"),
    (
        "vertical-align",
        "baseline middle top bottom text-top text-bottom sub super",
    ),
    ("stroke-linecap", "butt round square"),
    ("stroke-linejoin", "miter round bevel"),
    ("fill-rule", "nonzero evenodd"),
    ("text-anchor", "start middle end"),
    ("grid-auto-flow", "row column dense"),
    ("user-select", "none auto"),
    ("appearance", "none auto"),
];

pub const LENGTHS: &[(&str, u8, &str)] = &[
    ("width", PERCENT, "auto min-content max-content fit-content"),
    (
        "height",
        PERCENT,
        "auto min-content max-content fit-content",
    ),
    ("min-width", PERCENT, "auto"),
    ("min-height", PERCENT, "auto"),
    ("max-width", PERCENT, "none"),
    ("max-height", PERCENT, "none"),
    ("margin-top", PERCENT | NEGATIVE, "auto"),
    ("margin-right", PERCENT | NEGATIVE, "auto"),
    ("margin-bottom", PERCENT | NEGATIVE, "auto"),
    ("margin-left", PERCENT | NEGATIVE, "auto"),
    ("padding-top", PERCENT, ""),
    ("padding-right", PERCENT, ""),
    ("padding-bottom", PERCENT, ""),
    ("padding-left", PERCENT, ""),
    ("top", PERCENT | NEGATIVE, "auto"),
    ("right", PERCENT | NEGATIVE, "auto"),
    ("bottom", PERCENT | NEGATIVE, "auto"),
    ("left", PERCENT | NEGATIVE, "auto"),
    ("row-gap", PERCENT, "normal"),
    ("column-gap", PERCENT, "normal"),
    (
        "flex-basis",
        PERCENT,
        "auto content min-content max-content",
    ),
    ("border-top-width", 0, "thin medium thick"),
    ("border-right-width", 0, "thin medium thick"),
    ("border-bottom-width", 0, "thin medium thick"),
    ("border-left-width", 0, "thin medium thick"),
    ("outline-width", 0, "thin medium thick"),
    ("outline-offset", NEGATIVE, ""),
    ("letter-spacing", NEGATIVE, "normal"),
    ("word-spacing", NEGATIVE, "normal"),
    ("text-decoration-thickness", 0, "auto from-font"),
    ("text-underline-offset", NEGATIVE, "auto"),
    ("perspective", 0, "none"),
];

pub const COLOURS: &[&str] = &[
    "color",
    "background-color",
    "border-top-color",
    "border-right-color",
    "border-bottom-color",
    "border-left-color",
    "outline-color",
    "text-decoration-color",
    "caret-color",
    "accent-color",
    "fill",
    "stroke",
    "stop-color",
];

pub const NUMBERS: &[(&str, f64, f64)] = &[
    ("opacity", 0.0, 1.0),
    ("flex-grow", 0.0, 1e6),
    ("flex-shrink", 0.0, 1e6),
    ("order", -1e4, 1e4),
    ("z-index", -1e6, 1e6),
    ("fill-opacity", 0.0, 1.0),
    ("stroke-opacity", 0.0, 1.0),
    ("stop-opacity", 0.0, 1.0),
    ("line-clamp", 1.0, 1000.0),
];

pub const OTHERS: &[&str] = &[
    "margin",
    "padding",
    "inset",
    "gap",
    "overflow",
    "border",
    "border-width",
    "border-style",
    "border-color",
    "border-top",
    "border-right",
    "border-bottom",
    "border-left",
    "border-radius",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
    "outline",
    "flex",
    "flex-flow",
    "place-items",
    "place-content",
    "place-self",
    "grid-template-columns",
    "grid-template-rows",
    "grid-template-areas",
    "grid-auto-columns",
    "grid-auto-rows",
    "grid-template",
    "grid-row",
    "grid-column",
    "grid-area",
    "grid-row-start",
    "grid-row-end",
    "grid-column-start",
    "grid-column-end",
    "aspect-ratio",
    "font",
    "font-family",
    "font-size",
    "font-weight",
    "line-height",
    "font-feature-settings",
    "font-variation-settings",
    "text-decoration",
    "text-shadow",
    "background",
    "background-image",
    "background-size",
    "background-position",
    "background-repeat",
    "background-clip",
    "background-blend-mode",
    "box-shadow",
    "filter",
    "backdrop-filter",
    "clip-path",
    "mask-image",
    "transform",
    "transform-origin",
    "perspective-origin",
    "translate",
    "rotate",
    "scale",
    "object-position",
    "list-style",
    "content",
    "transition",
    "transition-property",
    "transition-duration",
    "transition-timing-function",
    "transition-delay",
    "animation",
    "animation-name",
    "animation-duration",
    "animation-timing-function",
    "animation-delay",
    "animation-iteration-count",
    "animation-direction",
    "animation-fill-mode",
    "animation-play-state",
    "stroke-width",
    "stroke-dasharray",
    "stroke-dashoffset",
    "margin-inline",
    "margin-block",
    "padding-inline",
    "padding-block",
    "inset-inline",
    "inset-block",
];

const HINTS: &[(&str, &str)] = &[
    ("float", "use display: flex or grid"),
    ("clear", "use display: flex or grid"),
    ("columns", "use display: grid"),
    (
        "column-count",
        "use display: grid with grid-template-columns",
    ),
    (
        "column-width",
        "use display: grid with repeat(auto-fill, minmax(…, 1fr))",
    ),
    (
        "grid",
        "write grid-template-columns, grid-template-rows and grid-auto-flow",
    ),
    ("all", "set the properties you want to change"),
    ("table-layout", "use display: grid or the Table component"),
    (
        "border-collapse",
        "use display: grid with gap, or the Table component",
    ),
    ("border-spacing", "use display: grid with gap"),
    (
        "border-image",
        "use a gradient background behind an element with padding",
    ),
    (
        "border-image-source",
        "use a gradient background behind an element with padding",
    ),
    (
        "background-attachment",
        "Apps scroll inside their own box; leave it out",
    ),
    ("background-origin", "use padding or background-position"),
    ("mask", "use mask-image with a gradient, or clip-path"),
    ("mask-size", "only mask-image with a gradient is supported"),
    ("text-wrap", "break lines with <br /> or max-width"),
    ("text-indent", "use padding-left"),
    ("hyphens", "use overflow-wrap: break-word"),
    ("writing-mode", "use transform: rotate(90deg)"),
    ("direction", "text direction follows the text"),
    ("resize", "give the element a size"),
    ("touch-action", "leave it out"),
    ("scroll-behavior", "leave it out"),
    ("scroll-snap-type", "leave it out"),
    ("overscroll-behavior", "leave it out"),
    ("contain", "leave it out; Liquid bounds every App"),
    ("content-visibility", "leave it out"),
    (
        "container-type",
        "@media (min-width: …) measures the App's own width",
    ),
    (
        "container",
        "@media (min-width: …) measures the App's own width",
    ),
    ("animation-timeline", "use @keyframes with a duration"),
    ("transition-behavior", "leave it out"),
    ("offset-path", "use @keyframes with translate and rotate"),
    ("font-synthesis", "leave it out"),
    ("zoom", "use transform: scale()"),
    ("color-scheme", "use @media (prefers-color-scheme: dark)"),
    ("text-rendering", "leave it out"),
    ("-webkit-font-smoothing", "leave it out"),
    ("-moz-osx-font-smoothing", "leave it out"),
    ("-webkit-tap-highlight-color", "leave it out"),
    ("-webkit-overflow-scrolling", "leave it out"),
    ("src", "it belongs in @font-face"),
];

pub fn canonical(name: &str) -> &str {
    match name {
        "-webkit-background-clip" => "background-clip",
        "-webkit-backdrop-filter" => "backdrop-filter",
        "-webkit-line-clamp" => "line-clamp",
        "-webkit-user-select" => "user-select",
        "-webkit-appearance" => "appearance",
        "-webkit-mask-image" => "mask-image",
        "word-wrap" => "overflow-wrap",
        "grid-gap" => "gap",
        "grid-row-gap" => "row-gap",
        "grid-column-gap" => "column-gap",
        "inline-size" => "width",
        "block-size" => "height",
        "min-inline-size" => "min-width",
        "max-inline-size" => "max-width",
        "min-block-size" => "min-height",
        "max-block-size" => "max-height",
        "margin-inline-start" => "margin-left",
        "margin-inline-end" => "margin-right",
        "margin-block-start" => "margin-top",
        "margin-block-end" => "margin-bottom",
        "padding-inline-start" => "padding-left",
        "padding-inline-end" => "padding-right",
        "padding-block-start" => "padding-top",
        "padding-block-end" => "padding-bottom",
        "inset-inline-start" => "left",
        "inset-inline-end" => "right",
        "inset-block-start" => "top",
        "inset-block-end" => "bottom",
        "border-inline-start" => "border-left",
        "border-inline-end" => "border-right",
        "border-block-start" => "border-top",
        "border-block-end" => "border-bottom",
        "font-variant" => "font-variant-numeric",
        other => other,
    }
}

fn all_names() -> impl Iterator<Item = &'static str> {
    let listed = OTHERS.iter().chain(COLOURS).copied();
    listed
        .chain(KEYWORDS.iter().map(|(name, _)| *name))
        .chain(LENGTHS.iter().map(|(name, ..)| *name))
        .chain(NUMBERS.iter().map(|(name, ..)| *name))
}

pub fn known(name: &str) -> Option<&'static str> {
    all_names().find(|known| *known == name)
}

pub fn unknown(name: &str) -> String {
    if let Some((_, hint)) = HINTS.iter().find(|(known, _)| *known == name) {
        return format!("the property {name} is not supported; {hint}");
    }
    let nearest = all_names().min_by_key(|known| distance(known, name));
    match nearest.filter(|known| distance(known, name) <= 1 + name.len() / 4) {
        Some(near) => format!("the property {name} is not supported; did you mean {near}?"),
        None => {
            format!("the property {name} is not supported; AUTHORING.md lists the supported ones")
        }
    }
}

fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.bytes().enumerate() {
            let swap = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = swap.min(row[j] + 1).min(corner + 1);
        }
    }
    row[b.len()]
}

pub fn longhands(name: &str) -> Option<Vec<&'static str>> {
    let name = canonical(name);
    let starts = |prefix: &str| {
        all_names()
            .filter(|known| known.starts_with(prefix))
            .collect()
    };
    let list: Vec<&'static str> = match name {
        "background" => starts("background-"),
        "border" => all_names()
            .filter(|known| {
                known.starts_with("border-")
                    && ["-width", "-color"].iter().any(|end| known.ends_with(end))
                    && known.matches('-').count() == 2
            })
            .collect(),
        "border-color" => SIDES
            .iter()
            .filter_map(|side| known(&format!("border-{side}-color")))
            .collect(),
        "border-width" => SIDES
            .iter()
            .filter_map(|side| known(&format!("border-{side}-width")))
            .collect(),
        "border-radius" => all_names()
            .filter(|known| known.ends_with("-radius") && *known != "border-radius")
            .collect(),
        "margin" | "padding" => SIDES
            .iter()
            .filter_map(|side| known(&format!("{name}-{side}")))
            .collect(),
        "inset" => vec!["top", "right", "bottom", "left"],
        "gap" => vec!["row-gap", "column-gap"],
        "flex" => vec!["flex-grow", "flex-shrink", "flex-basis"],
        "outline" => vec!["outline-width", "outline-color", "outline-offset"],
        name => vec![known(name)?],
    };
    Some(list)
}

pub const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
