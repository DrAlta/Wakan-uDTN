#![allow(dead_code)]
use super::{BeaconThrottling, HLU_SMOOTHING_DENOMINATOR};
use crate::wakan::Time;

impl<const TARGET_INTERVAL: Time, const MIN_BEACON_INTERVAL: Time>
    BeaconThrottling<TARGET_INTERVAL, MIN_BEACON_INTERVAL>
{
    pub fn compute_time_of_next_beacon(&mut self) {
        let mean = self.hlu_interval_welford.mean();
        let delta = 1.max(mean / HLU_SMOOTHING_DENOMINATOR);
        match TARGET_INTERVAL.cmp(&mean) {
            std::cmp::Ordering::Less => {
                //mean is greater than target interval so we need to speed up
                self.adjusted_beacon_interval -= delta;
            }
            std::cmp::Ordering::Equal => (),
            std::cmp::Ordering::Greater => {
                //mean is less than target interval so we need to slow down
                self.adjusted_beacon_interval += delta;
            }
        }

        // we should always wait at least the minimum between beacons
        if self.adjusted_beacon_interval < MIN_BEACON_INTERVAL {
            self.adjusted_beacon_interval = MIN_BEACON_INTERVAL;
        }
        let mut next_strike = self.time_of_last_hlu_broadcast + self.adjusted_beacon_interval;
        if self.midnight < 0 {
            next_strike = next_strike.saturating_sub(self.midnight.abs() as Time);
        } else {
            next_strike = next_strike.saturating_add(self.midnight as Time);
        };
        self.midnight = 0;
        self.time_of_next_beacon = next_strike;
    }
}
