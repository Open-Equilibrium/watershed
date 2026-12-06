use super::super::helpers::empty_workspace;
use crate::runtime::fs_guards::{
    PowerLoss, apply_power_loss, finish_durable_trace, start_durable_trace, sync_durable,
    truncate_durable, write_durable,
};
use std::fs;

#[test]
fn power_loss_keeps_synced_bytes_and_cuts_the_last_unsynced_write() {
    for (label, power_loss, expected) in [
        ("drop", PowerLoss::Drop, &b"synced\n"[..]),
        ("cut", PowerLoss::CutLastWrite, &b"synced\nunsynced"[..]),
    ] {
        let workspace = empty_workspace(&format!("power-loss-{label}"));
        let path = workspace.join("log.jsonl");
        let mut file = fs::File::create(&path).expect("log created");
        start_durable_trace(&workspace, None);
        write_durable(&mut file, &path, b"synced\n").expect("record written");
        sync_durable(&file, &path).expect("record synced");
        write_durable(&mut file, &path, b"unsynced\n").expect("record written");

        apply_power_loss(&workspace, power_loss);
        finish_durable_trace(&workspace);

        assert_eq!(fs::read(&path).expect("log reads"), expected, "{label}");
    }
}

#[test]
fn power_loss_restores_an_unsynced_truncation() {
    let workspace = empty_workspace("power-loss-unsynced-truncation");
    let path = workspace.join("log.jsonl");
    let mut file = fs::File::create(&path).expect("log created");
    start_durable_trace(&workspace, None);
    write_durable(&mut file, &path, b"original").expect("record written");
    sync_durable(&file, &path).expect("record synced");
    truncate_durable(&file, &path, 4).expect("record truncates");

    apply_power_loss(&workspace, PowerLoss::Drop);
    finish_durable_trace(&workspace);

    assert_eq!(fs::read(&path).expect("log reads"), b"original");
}
