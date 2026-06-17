use super::BeaconThrottling;
use crate::wakan::Time;

impl<const TARGET_INTERVAL: Time, const MIN_BEACON_INTERVAL: Time>
    BeaconThrottling<TARGET_INTERVAL, MIN_BEACON_INTERVAL>
{
    pub fn handle_beacon(&mut self, now: Time) {
        // update adjusted beacon interval

        let current_interval = now - self.time_of_last_hlu_received;

        self.hlu_interval_welford.update(current_interval);
        // update midmight
        if
        // if the least recaives HLU was the precessor to our heartbead
        self.time_of_last_hlu_broadcast > self.time_of_last_hlu_received
            &&
            // and the successor is not more that 4 mean intervals after precessor. 
            // 1 is when we expt use to heat beat then 2 is when we excpt our succesor 
            // but more that 4 and we assumes we just missed the HLU so don't update
            now <= self.time_of_last_hlu_received + (self.hlu_interval_welford.mean() * 4)
        {
            let midpoint = (self.time_of_last_hlu_received + now) / 2;

            let delta = ((self.time_of_last_hlu_broadcast.abs_diff(midpoint) * 9) / 10) as i32;
            if midpoint < self.time_of_last_hlu_broadcast {
                self.midnight = -delta;
            } else {
                self.midnight = delta;
            };
        }

        self.time_of_last_hlu_received = now;
    }
}
