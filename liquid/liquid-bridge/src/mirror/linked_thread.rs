use meta_harness_core::{EarlierTurns, LinkedThreadProblem};

use super::same_kinds;
use crate::api::linked_thread::{BridgeEarlierTurns, BridgeLinkedThreadProblem};

same_kinds! {
    BridgeEarlierTurns = EarlierTurns { None, More, Loading, Failed, Full }
    BridgeLinkedThreadProblem = LinkedThreadProblem {
        Disabled, UnknownLink, Expired, Rejected, Unreachable, ThreadNotFound, Incompatible,
        TooLarge, Unknown,
    }
}
