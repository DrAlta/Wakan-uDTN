use crate::wakan::{util::Welford, Time};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BeaconThrottling<const TARGET_INTERVAL: Time, const MIN_BEACON_INTERVAL: Time> {
    // Timestamp of the last received HLU packet that either increased or confirmed the hop_limit.
    pub(super) time_of_last_hlu_received: Time,
    // Timestamp of the last time this node broadcast an HLU packet.
    pub/*(super)*/ time_of_last_hlu_broadcast: Time,
    // EMA of receiving HLU packet that either increased or confirmed the hop_limit
    pub(super) hlu_interval_welford: Welford<Time>,
    // the offset from the clock that this nodes heartbeats should be broadcart at.
    pub(super) midnight: Time,

    pub(super) adjusted_beacon_interval: Time,

    pub/*(super)*/ time_of_next_beacon: Time,
}