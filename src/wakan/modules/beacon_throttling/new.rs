use crate::{Welford, wakan::{Time, modules::BeaconThrottling}};

impl<const TARGET_INTERVAL: Time, const MIN_BEACON_INTERVAL: Time> BeaconThrottling<TARGET_INTERVAL, MIN_BEACON_INTERVAL> {
    pub fn new() -> Self {
        Self {
            time_of_last_hlu_received: 0,
            time_of_last_hlu_broadcast: 0,
            hlu_interval_welford: Welford::new(),
            midnight: 0,
            adjusted_beacon_interval: TARGET_INTERVAL,
            time_of_next_beacon: 0,
        }
    }
}
