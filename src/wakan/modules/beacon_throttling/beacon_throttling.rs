use crate::wakan::{util::Welford, Time};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BeaconThrottling<const TARGET_INTERVAL: Time, const MIN_BEACON_INTERVAL: Time> {
    // Timestamp of the last received HLU packet that either increased or confirmed the hop_limit.
    pub(super) time_of_last_hlu_received: Time,
    // Timestamp of the last time this node broadcast an HLU packet.
    pub time_of_last_hlu_broadcast: Time,

    pub(super) adjusted_beacon_interval: Time,

    pub time_of_next_beacon: Time,

    // these track the avergave interval between
    pub running_over_target_interval: i16,
    pub running_under_target_interval: i16,
}
