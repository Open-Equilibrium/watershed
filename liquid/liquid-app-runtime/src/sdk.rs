pub const SDK_MODULE: &str = "liquid:app";
pub const JSX_FACTORY: &str = "h";
pub const JSX_FRAGMENT: &str = "Fragment";
pub const SDK_EXPORTS: [&str; 2] = [JSX_FACTORY, JSX_FRAGMENT];
pub const SDK_SOURCE: &str = "export function h(type, props, ...children) {\n  return { type, props: props ?? {}, children };\n}\nexport const Fragment = Symbol.for(\"liquid.fragment\");\n";
