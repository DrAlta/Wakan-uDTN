use crate::wakan::Time;
use super::BeaconThrottling;


impl<const TARGET_INTERVAL: Time, const MIN_BEACON_INTERVAL: Time> BeaconThrottling<TARGET_INTERVAL, MIN_BEACON_INTERVAL> {
    pub fn ready_to_beat(&self, now: Time) -> bool {
        println!("{now} >= {}? {}", self.time_of_next_beacon, now >= self.time_of_next_beacon);
        now >= self.time_of_next_beacon
    }
}
