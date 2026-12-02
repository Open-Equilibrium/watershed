#![allow(clippy::unwrap_used)]

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use liquid_channel::{liq_link_in, point_liq_link};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("liq-link-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_link_sits_in_the_support_folder() {
    assert_eq!(
        liq_link_in(Path::new("/Users/someone")),
        Path::new("/Users/someone/Library/Application Support/Liquid/bin/liq")
    );
}

#[test]
fn a_fresh_stale_or_plain_link_points_at_the_bundled_liq_and_a_correct_one_is_kept() {
    let dir = folder("points");
    let bundled = dir.join("Liquid.app/Contents/MacOS/liq");
    let link = dir.join("support/bin/liq");

    point_liq_link(&link, &bundled).unwrap();
    assert_eq!(std::fs::read_link(&link).unwrap(), bundled);

    let kept = std::fs::symlink_metadata(&link).unwrap().ino();
    point_liq_link(&link, &bundled).unwrap();
    assert_eq!(std::fs::symlink_metadata(&link).unwrap().ino(), kept);

    let moved = dir.join("Liquid-old.app/Contents/MacOS/liq");
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&moved, &link).unwrap();
    point_liq_link(&link, &bundled).unwrap();
    assert_eq!(std::fs::read_link(&link).unwrap(), bundled);

    std::fs::remove_file(&link).unwrap();
    std::fs::write(&link, b"an old copy").unwrap();
    point_liq_link(&link, &bundled).unwrap();
    assert_eq!(std::fs::read_link(&link).unwrap(), bundled);

    std::fs::remove_dir_all(&dir).unwrap();
}
