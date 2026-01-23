#![allow(dead_code)]
use crate::wakan::{
    wireless_nodes::distributed_dict_node::{
        hop_limit_update::TARGET_INTERVAL, HopLimitUpdate,HLU_SMOOTHING_DENOMINATOR,
        HLU_SMOOTHING_NUMERATOR,
    },
    Time,
};

impl HopLimitUpdate {
    fn handle_hop_limit_update_packet(&mut self, requested_hop_limit: u8, now: Time) {
        if requested_hop_limit < self.hop_limit {
            return;
        }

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

            let local_time = ((midpoint + self.adjusted_beacon_interval) - self.midnight) % (self.adjusted_beacon_interval * 2);

            let x = (((self.midnight + self.adjusted_beacon_interval) * 9) + local_time) / 10;
            self.midnight = x % TARGET_INTERVAL
        }

        self.time_of_last_hlu_received = now;
        if requested_hop_limit > self.hop_limit {
            // update hop_limit
            self.hop_limit = requested_hop_limit;
            self.time_of_next_beacon = now;
        }
    }
}
