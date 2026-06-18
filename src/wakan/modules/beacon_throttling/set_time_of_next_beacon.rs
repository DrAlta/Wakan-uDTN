use super::BeaconThrottling;
use crate::wakan_sim::Time;

impl<const TARGET_INTERVAL: Time, const MIN_BEACON_INTERVAL: Time>
    BeaconThrottling<TARGET_INTERVAL, MIN_BEACON_INTERVAL>
{
    pub fn set_time_of_next_beacon(&mut self, time: Time) {
        self.time_of_next_beacon = time;
    }
}
