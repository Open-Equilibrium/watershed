#![allow(clippy::unwrap_used)]

use std::path::Path;

use liquid_channel::liq_link_in;

#[test]
fn the_link_sits_in_the_support_folder() {
    assert_eq!(
        liq_link_in(Path::new("/Users/someone")),
        Path::new("/Users/someone/Library/Application Support/Liquid/bin/liq")
    );
}
