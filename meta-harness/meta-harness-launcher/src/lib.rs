mod copies;
mod files;
mod installation;
mod launcher;
mod message;
mod programs;
mod versions;

pub use copies::COPIES;
pub use files::{is_program, real_place, this_program};
pub use installation::{Held, Installation, LAUNCH, Outcome, State};
pub use launcher::{Launcher, Limits};
pub use message::{FromVersion, ToVersion};
pub use versions::{Prepared, bundle_info};

#[cfg(test)]
mod tests;
