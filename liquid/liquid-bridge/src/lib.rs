#[cfg(all(feature = "test-harness", not(debug_assertions)))]
compile_error!("test-harness opens a Workspace with a given key and never ships");

macro_rules! forward {
    ($field:ident; $(
        $name:ident($($arg:ident: $ty:ty),*) -> $result:ty
            = ($($value:expr),*) $(=> $map:path)?;
    )*) => {$(
        pub fn $name(&self, $($arg: $ty),*) -> Result<$result, String> {
            run(self.$field.$name($($value),*))$(.map($map))?
        }
    )*};
}

mod answers;
pub mod api;
mod app_action;
mod app_asset;
mod app_query;
mod app_view;
mod beside;
mod channel;
mod charts;
mod convert;
#[cfg(any(test, feature = "test-harness"))]
#[path = "harness/model.rs"]
mod fake_model;
mod following;
#[allow(clippy::unwrap_used)]
mod frb_generated;
mod given;
#[cfg(feature = "test-harness")]
#[doc(hidden)]
pub mod harness;
mod host_sets;
mod import;
mod keys;
mod life;
mod linked;
mod message;
mod mirror;
mod opening;
mod pieces;
mod render;
mod replica_store;
mod screen;
mod stage;
mod state;
mod stream;
mod subscriptions;
mod threads;
mod tidy;
mod turns;
mod typing;
mod waiting;
mod wire;

pub use liquid_app_layout;

#[cfg(test)]
mod tests;
