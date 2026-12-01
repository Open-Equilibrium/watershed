pub const SDK_MODULE: &str = "liquid:app";
pub const JSX_FACTORY: &str = "h";
pub const JSX_FRAGMENT: &str = "Fragment";
pub const SDK_EXPORTS: [&str; 16] = [
    JSX_FACTORY,
    JSX_FRAGMENT,
    "app",
    "table",
    "query",
    "action",
    "text",
    "number",
    "date",
    "checkbox",
    "file",
    "button",
    "select",
    "formula",
    "link",
    "connection",
];
pub const SDK_SOURCE: &str = include_str!("sdk.js");
