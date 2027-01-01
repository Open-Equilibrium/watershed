mod copies;
mod files;
mod home;
mod installation;
mod launcher;
mod message;
mod programs;
mod space;
mod versions;

pub use copies::{COPIES, DATABASES};
pub use files::{is_program, real_place, rename_durably, this_program, write_record};
pub use home::{check_home, home_in_use, open_home, release_home};
pub use installation::{Before, Held, Installation, LAUNCH, Outcome, State, version_of};
pub use launcher::{Launcher, Limits};
pub use message::{FromVersion, ToVersion};
pub use space::{check_space, size_of_databases};
pub use versions::{Prepared, Staged, bundle_info};

#[cfg(test)]
mod tests;
