#[cfg(feature = "worker")]
mod bridge;
#[cfg(feature = "worker")]
mod cache;
#[cfg(feature = "worker")]
mod canvas;
#[cfg(feature = "worker")]
mod css;
#[cfg(feature = "worker")]
mod engine;
mod error;
#[cfg(feature = "worker")]
mod fault;
#[cfg(feature = "worker")]
mod font;
mod font_check;
mod host;
mod limits;
#[cfg(feature = "worker")]
mod look;
#[cfg(feature = "worker")]
mod names;
mod protocol;
mod sandbox;
#[cfg(all(test, feature = "worker"))]
mod tests;
#[cfg(feature = "worker")]
mod transform;
#[cfg(feature = "worker")]
mod tree;
#[cfg(feature = "worker")]
mod view;
#[cfg(feature = "worker")]
mod worker;

pub use error::{AppError, AppErrorKind};
#[cfg(feature = "worker")]
pub use font::CappedAllocator;
pub use font_check::{Dropped, RebuiltFont, rebuild_font};
pub use host::{AppWorker, Host, LoadReport, ViewRequest, worker_program};
pub use limits::*;
pub use sandbox::{Confinement, SEATBELT_PROFILE};
#[cfg(feature = "worker")]
pub use worker::worker_main;

pub const SDK_DECLARATIONS: &str = include_str!("liquid-app.d.ts");
