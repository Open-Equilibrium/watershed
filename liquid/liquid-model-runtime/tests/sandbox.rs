#![cfg(target_os = "macos")]
#![allow(clippy::unwrap_used)]

use confined_worker::probe::learned_under;
use liquid_model_runtime::SEATBELT_PROFILE;

#[test]
fn the_seatbelt_profile_leaves_the_model_only_what_the_graphics_chip_needs() {
    let learned = learned_under(SEATBELT_PROFILE).unwrap();
    let left = [
        "the drivers",
        "the driver IOAccelerator 5",
        "the end of a program from the process's queue",
        "the end of a program from a loop's queue",
        "the version of macOS",
        "asked everything",
    ];
    assert_eq!(learned, left);
}
