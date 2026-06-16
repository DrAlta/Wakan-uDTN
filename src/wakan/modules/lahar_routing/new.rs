use crate::wakan::modules::beacon_throttling::BeaconThrottling;
use crate::wakan::modules::lahar_routing::{LaharRouting, DEFAULT_HOP_LIMIT, MIN_BEACON_INTERVAL};

impl LaharRouting {
    pub fn new() -> Self {
        let mut beacon_throttling = BeaconThrottling::new();
        beacon_throttling.set_time_of_next_beacon(MIN_BEACON_INTERVAL);
        Self {
            hop_limit: DEFAULT_HOP_LIMIT,
            beacon_throttling,
        }
    }
}
