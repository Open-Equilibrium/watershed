use rquickjs::{Context, Module, Runtime, module::WriteOptions};

pub const SDK_MODULE: &str = "liquid:app";
pub const SDK_SOURCE: &str = concat!(
    include_str!("sdk/markup.js"),
    include_str!("sdk/data.js"),
    include_str!("sdk/editable.js"),
    include_str!("sdk/view.js"),
    include_str!("sdk/hooks.js"),
    include_str!("sdk/timers.js"),
    include_str!("sdk/values.js"),
    include_str!("sdk/parts.js"),
    include_str!("sdk/fields.js"),
    include_str!("sdk/forms.js"),
    include_str!("sdk/files.js"),
    include_str!("sdk/layers.js"),
    include_str!("sdk/events.js"),
    include_str!("sdk/looks.js"),
    include_str!("sdk/find.js"),
    include_str!("sdk/elements.js"),
    include_str!("sdk/states.js"),
    include_str!("sdk/canvas.js"),
    include_str!("sdk/window.js"),
);

pub fn compiled(sdk: &str) -> rquickjs::Result<Vec<u8>> {
    let context = Context::full(&Runtime::new()?)?;
    context.with(|ctx| Module::declare(ctx, SDK_MODULE, sdk)?.write(WriteOptions::default()))
}
