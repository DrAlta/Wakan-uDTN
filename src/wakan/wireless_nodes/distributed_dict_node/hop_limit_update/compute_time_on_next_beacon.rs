#![allow(dead_code)]
use crate::wakan::{
    wireless_nodes::distributed_dict_node::{HLU_SMOOTHING_DENOMINATOR, HopLimitUpdate, hop_limit_update::{MIN_BEACON_INTERVAL, TARGET_INTERVAL}}
};

impl HopLimitUpdate {
    pub fn compute_time_on_next_beacon(&mut self) {
        let mean = self.hlu_interval_welford.mean();
        match TARGET_INTERVAL.cmp(&mean) {
            std::cmp::Ordering::Less => {
                //mean is greater than target interval so we need to speed up
                self.adjusted_beacon_interval -= 1.max(mean / HLU_SMOOTHING_DENOMINATOR)
            },
            std::cmp::Ordering::Equal => (),
            std::cmp::Ordering::Greater => {
                //mean is less than target interval so we need to slow down
                self.adjusted_beacon_interval += 1.max(mean / HLU_SMOOTHING_DENOMINATOR)
            },
        }

        // we should always wait at least the minimum between beacons
        if self.adjusted_beacon_interval < MIN_BEACON_INTERVAL {
            self.adjusted_beacon_interval = MIN_BEACON_INTERVAL;
        }
        let next_strike = self.time_of_last_hlu_broadcast + self.adjusted_beacon_interval + self.midnight;
        self.time_of_next_beacon = next_strike;
    }
}
