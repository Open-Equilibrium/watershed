use super::tokens::Token;

const NAMES: [&str; 39] = [
    "-webkit-datetime-edit",
    "-webkit-datetime-edit-fields-wrapper",
    "-webkit-datetime-edit-text",
    "-webkit-datetime-edit-month-field",
    "-webkit-datetime-edit-day-field",
    "-webkit-datetime-edit-year-field",
    "-webkit-datetime-edit-hour-field",
    "-webkit-datetime-edit-minute-field",
    "-webkit-datetime-edit-second-field",
    "-webkit-datetime-edit-millisecond-field",
    "-webkit-datetime-edit-ampm-field",
    "-webkit-datetime-edit-week-field",
    "-webkit-calendar-picker-indicator",
    "-webkit-inner-spin-button",
    "-webkit-outer-spin-button",
    "-webkit-search-cancel-button",
    "-webkit-color-swatch-wrapper",
    "-webkit-color-swatch",
    "-webkit-slider-container",
    "-liquid-marks",
    "-webkit-slider-runnable-track",
    "-webkit-slider-thumb",
    "-webkit-progress-inner-element",
    "-webkit-progress-bar",
    "-webkit-progress-value",
    "-webkit-meter-inner-element",
    "-webkit-meter-bar",
    "-webkit-meter-optimum-value",
    "-webkit-meter-suboptimum-value",
    "-webkit-meter-even-less-good-value",
    "-webkit-details-marker",
    "file-selector-button",
    "-webkit-search-decoration",
    "-webkit-scrollbar",
    "-webkit-scrollbar-thumb",
    "-webkit-scrollbar-track",
    "-webkit-scrollbar-track-piece",
    "-webkit-scrollbar-button",
    "-webkit-scrollbar-corner",
];

const SCROLLBAR: &str = "::-webkit-scrollbar";

pub fn scrollbar(tag: &str) -> Option<&str> {
    tag.strip_prefix(SCROLLBAR)
}

pub fn bars_only(name: &str) -> bool {
    matches!(
        name,
        "horizontal"
            | "vertical"
            | "start"
            | "end"
            | "increment"
            | "decrement"
            | "single-button"
            | "double-button"
            | "no-button"
            | "corner-present"
            | "window-inactive"
    )
}

pub fn is_part(tag: &str) -> bool {
    tag.starts_with("::")
}

pub fn named(token: &Token) -> Result<String, String> {
    let Token::Ident(name) = token else {
        return Err("'::' needs a name".into());
    };
    if name == "-webkit-file-upload-button" {
        return Ok("::file-selector-button".into());
    }
    if NAMES.contains(&name.as_str()) || name.starts_with("-liquid-") {
        return Ok(format!("::{name}"));
    }
    Err(format!("::{name} is not supported; {}", instead(name)))
}

fn instead(name: &str) -> &'static str {
    match name {
        _ if name.contains("slider") || name.contains("range") => {
            "use ::-webkit-slider-runnable-track or ::-webkit-slider-thumb"
        }
        _ if name.contains("progress") => "use ::-webkit-progress-bar or ::-webkit-progress-value",
        _ if name.contains("meter") => {
            "use ::-webkit-meter-bar, ::-webkit-meter-optimum-value, ::-webkit-meter-suboptimum-value or ::-webkit-meter-even-less-good-value"
        }
        _ if name.contains("scrollbar") => "use scrollbar-width and scrollbar-color",
        "selection" => "selected text keeps the colour of the system",
        "details-content" => "put the content in a <div> and style that",
        _ => {
            "use ::before, ::after, ::placeholder, ::marker, ::backdrop or a part of a field such as ::-webkit-datetime-edit, ::-webkit-calendar-picker-indicator, ::-webkit-inner-spin-button, ::-webkit-search-cancel-button or ::-webkit-color-swatch"
        }
    }
}
