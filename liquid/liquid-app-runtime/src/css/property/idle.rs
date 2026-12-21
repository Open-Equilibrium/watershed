const ANY: &str = "-webkit-font-smoothing -webkit-tap-highlight-color -webkit-overflow-scrolling -webkit-locale -webkit-rtl-ordering -webkit-user-drag -webkit-user-modify -webkit-app-region app-region text-size-adjust print-color-adjust color-rendering buffered-rendering break-after break-before break-inside column-break-after column-break-before column-break-inside orphans widows page page-orientation page-margin-safety speak dynamic-range-limit forced-color-adjust view-transition-name view-transition-class view-transition-group view-transition-scope overlay math-depth math-shift math-style interest-delay interest-delay-start interest-delay-end scroll-target-group scroll-initial-target scroll-axis-lock reading-flow reading-order hyphenate-limit-chars anchor-name anchor-scope position-anchor position-visibility position-try position-try-order position-try-fallbacks timeline-scope trigger-scope scroll-timeline scroll-timeline-name scroll-timeline-axis view-timeline view-timeline-name view-timeline-axis view-timeline-inset pointer-timeline scroll-behavior scrollbar-gutter overflow-anchor overscroll-behavior overscroll-behavior-x overscroll-behavior-y overscroll-behavior-inline overscroll-behavior-block scroll-snap-stop scroll-snap-align window-drag lighting-color flood-color flood-opacity color-interpolation-filters frame-sizing ruby-align ruby-overhang ruby-position clear shape-margin shape-image-threshold column-fill column-span text-orientation text-combine-upright border-image-slice border-image-width border-image-outset border-image-repeat offset-distance offset-rotate offset-anchor offset-position text-emphasis-color text-emphasis-position mask-type animation-range animation-range-start animation-range-end animation-trigger text-box-edge";
const SCROLLS: [&str; 2] = ["scroll-margin", "scroll-padding"];

const ONLY: &[(&str, &str, &str)] = &[
    ("float", "none", "use display: flex or grid"),
    (
        "columns",
        "auto",
        "use display: grid with one element for each column",
    ),
    (
        "column-count",
        "auto",
        "use display: grid with one element for each column",
    ),
    (
        "column-width",
        "auto",
        "use display: grid with one element for each column",
    ),
    (
        "writing-mode",
        "horizontal-tb lr lr-tb",
        "use transform: rotate(90deg)",
    ),
    (
        "column-rule",
        "none",
        "use border-left on every element but the first",
    ),
    (
        "column-rule-style",
        "none",
        "use border-left on every element but the first",
    ),
    (
        "row-rule",
        "none",
        "use border-top on every element but the first",
    ),
    (
        "row-rule-style",
        "none",
        "use border-top on every element but the first",
    ),
    ("rule", "none", "use borders on the elements"),
    ("rule-style", "none", "use borders on the elements"),
    ("border-shape", "none", "use border-radius or clip-path"),
    ("text-fit", "none", "set font-size"),
    (
        "border-image",
        "none",
        "put a gradient background behind an element with padding",
    ),
    (
        "border-image-source",
        "none",
        "put a gradient background behind an element with padding",
    ),
    ("shape-outside", "none", "place the text in its own box"),
    (
        "object-view-box",
        "none",
        "use object-fit and object-position",
    ),
    ("offset", "none auto", "use @keyframes with transform"),
    ("offset-path", "none", "use @keyframes with transform"),
    ("initial-letter", "normal", "wrap the letter in a span"),
    (
        "box-decoration-break",
        "slice",
        "give each line its own element",
    ),
    ("text-emphasis", "none", "draw the marks yourself"),
    ("text-emphasis-style", "none", "draw the marks yourself"),
    ("text-decoration-inset", "0 auto", "leave it out"),
    ("font-size-adjust", "none", "set font-size"),
    (
        "animation-composition",
        "replace",
        "put one of the animations on a wrapper",
    ),
    ("transition-behavior", "normal", "leave it out"),
    (
        "animation-timeline",
        "auto",
        "use @keyframes with a duration",
    ),
    ("scroll-snap-type", "none", "leave it out"),
    ("scroll-marker-group", "none", "leave it out"),
    (
        "position-area",
        "none",
        "place the element with top, right, bottom or left",
    ),
    ("text-spacing-trim", "normal space-first", "leave it out"),
    ("text-autospace", "no-autospace", "leave it out"),
    ("text-justify", "auto", "leave it out"),
    (
        "text-underline-position",
        "auto from-font",
        "use text-underline-offset",
    ),
    ("text-box", "normal", "use line-height"),
    ("text-box-trim", "none", "use line-height"),
    ("font-palette", "normal", "leave it out"),
    (
        "font-variant-alternates",
        "normal",
        "use font-feature-settings",
    ),
    (
        "font-variant-position",
        "normal",
        "use vertical-align and font-size",
    ),
    ("font-variant-emoji", "normal", "leave it out"),
    ("font-language-override", "normal", "leave it out"),
    ("hyphenate-character", "auto", "leave it out"),
    ("caret-animation", "auto", "leave it out"),
    ("caret-shape", "auto", "leave it out"),
    (
        "image-orientation",
        "from-image",
        "turn the image with transform",
    ),
    (
        "interpolate-size",
        "numeric-only",
        "animate between lengths",
    ),
    ("color-interpolation", "auto srgb", "leave it out"),
    (
        "alignment-baseline",
        "auto baseline alphabetic",
        "use dominant-baseline",
    ),
    (
        "baseline-shift",
        "0 baseline",
        "use a tspan-free text with its own y",
    ),
    ("baseline-source", "auto", "use align-items: baseline"),
    ("line-break", "auto normal", "leave it out"),
    ("corner-shape", "round", "use border-radius"),
    ("corner-top-left-shape", "round", "use border-radius"),
    ("corner-top-right-shape", "round", "use border-radius"),
    ("corner-bottom-left-shape", "round", "use border-radius"),
    ("corner-bottom-right-shape", "round", "use border-radius"),
    (
        "-webkit-text-security",
        "none",
        "use an input of type password",
    ),
    (
        "-webkit-box-reflect",
        "none",
        "draw the reflection as its own element",
    ),
    ("-webkit-mask-box-image", "none", "use mask-image"),
    ("-webkit-line-grid", "none", "leave it out"),
];

pub fn is_ignored(name: &str) -> bool {
    let mut scrolls = SCROLLS
        .iter()
        .filter_map(|prefix| name.strip_prefix(prefix));
    ANY.split(' ').any(|known| known == name)
        || scrolls.any(|side| side.is_empty() || side.starts_with('-'))
}

pub fn only(name: &str) -> Option<(&'static str, &'static str)> {
    let found = ONLY.iter().find(|(known, ..)| *known == name)?;
    Some((found.1, found.2))
}

pub fn is_idle(name: &str) -> bool {
    is_ignored(name) || only(name).is_some()
}
