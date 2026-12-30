#[cfg(target_os = "linux")]
pub(crate) mod agent_slice;
mod cli;
mod client;
mod http;
mod instances;
pub(crate) mod left_behind;
mod live;
mod projection;
pub(crate) mod server;
mod shell;

pub use live::Watch;

pub(crate) use cli::{
    LINK_PAIRING_LABEL, Verified, end_session, link, links, migrate, pairing_code, pairing_codes,
    revoke_pairing_code, sessions, unlink, verified,
};
pub(crate) use client::{Client, Failure, LOST_CALL, Pause, Subscription, thread_id_taken};
pub use client::{FIRST_WAIT, in_time};
pub(crate) use http::{FilePart, Socket};
pub(crate) use instances::Using;
pub use left_behind::running_t3;
pub(crate) use left_behind::{runtime_file, stop_left_behind};
pub(crate) use projection::{Change, Projection, grown, items_of, prompt_of, size, unfinished};
pub(crate) use server::Server;
pub use server::t3_version;
pub(crate) use shell::RESOLVED;
#[cfg(test)]
pub(crate) use shell::SHELL;

use serde_json::Value;

pub(crate) const SAFE_INTEGER_MAX: u64 = (1 << 53) - 1;

pub(crate) fn fresh_id(prefix: &str) -> String {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).expect("the operating system provides random bytes");
    format!("{prefix}-{}", crate::util::hex(&bytes))
}

pub(crate) fn is_id(prefix: &str, id: &str) -> bool {
    id.strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|hex| {
            hex.len() == 24
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

pub(crate) fn iso(ms: u64) -> String {
    let stamp = jiff::Timestamp::from_millisecond(i64::try_from(ms).unwrap_or(i64::MAX))
        .unwrap_or(jiff::Timestamp::MAX);
    format!("{stamp:.3}")
}

pub(crate) fn millis(value: &Value) -> Option<u64> {
    u64::try_from(crate::util::rfc3339_millis(value.as_str()?)?).ok()
}
