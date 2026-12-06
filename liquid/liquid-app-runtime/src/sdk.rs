#[cfg(feature = "worker")]
pub const SDK_MODULE: &str = "liquid:app";
#[cfg(feature = "worker")]
pub const JSX_FACTORY: &str = "h";
#[cfg(feature = "worker")]
pub const JSX_FRAGMENT: &str = "Fragment";
#[cfg(feature = "worker")]
pub const SDK_EXPORTS: &[&str] = &[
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
    "useState",
    "useQuery",
    "useAction",
    "Stack",
    "Row",
    "Card",
    "Heading",
    "Text",
    "Button",
    "TextField",
    "NumberField",
    "DateField",
    "Select",
    "Checkbox",
    "Segments",
    "Table",
    "Drawing",
    "Rect",
    "Circle",
    "Line",
    "Path",
    "Label",
];
#[cfg(feature = "worker")]
pub const SDK_SOURCE: &str = include_str!("sdk.js");
pub const SDK_DECLARATIONS: &str = include_str!("liquid-app.d.ts");
