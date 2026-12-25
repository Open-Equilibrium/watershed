mod frame;
mod launch;
#[cfg(unix)]
mod left_open;
#[cfg(all(target_os = "macos", feature = "unconfined-for-tests"))]
pub mod probe;
mod process;

pub use frame::{frame, frame_bytes, read_frame};
pub use launch::{Confinement, Launch, resolved, shipped_program};
#[cfg(unix)]
pub use left_open::close_what_the_host_left_open;
pub use process::Process;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    NotStarted(String),
    Channel(String),
    TooBig(usize),
    TimedOut,
    Stopped,
}
