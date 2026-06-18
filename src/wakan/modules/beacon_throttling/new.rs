use super::BeaconThrottling;
use crate::wakan_sim::Time;

impl<const TARGET_INTERVAL: Time, const MIN_BEACON_INTERVAL: Time>
    BeaconThrottling<TARGET_INTERVAL, MIN_BEACON_INTERVAL>
{
    pub fn new() -> Self {
        Self {
            time_of_last_hlu_received: 0,
            time_of_last_hlu_broadcast: 0,
            adjusted_beacon_interval: TARGET_INTERVAL,
            time_of_next_beacon: 0,
            running_over_target_interval: 0,
            running_under_target_interval: 0,
        }
    }
}
