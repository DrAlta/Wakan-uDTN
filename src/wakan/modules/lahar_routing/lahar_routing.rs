use crate::wakan::modules::beacon_throttling::BeaconThrottling;
use crate::wakan::modules::lahar_routing::{MIN_BEACON_INTERVAL, TARGET_INTERVAL};
use crate::wakan_sim::Time;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LaharRouting {
    // The current maximum number of hops for discovery messages.
    pub(super) hop_limit: u8,
    pub(super) beacon_throttling: BeaconThrottling<TARGET_INTERVAL, MIN_BEACON_INTERVAL>,
}

impl LaharRouting {
    pub fn compute_time_of_next_beacon(&mut self) {
        self.beacon_throttling.compute_time_of_next_beacon();
    }
    pub fn hop_limit(&self) -> u8 {
        self.hop_limit
    }

    pub fn set_time_of_next_beacon(&mut self, when: Time) {
        self.beacon_throttling.set_time_of_next_beacon(when);
    }
    pub fn handle_seld_beacon(&mut self, now: Time) {
        self.beacon_throttling.handle_self_beacon(now);
    }
}
