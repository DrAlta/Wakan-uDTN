#![allow(dead_code)]
use crate::wakan::{
    Time, wireless_nodes::distributed_dict_node::{
        HLU_SMOOTHING_DENOMINATOR, HLU_SMOOTHING_NUMERATOR, HopLimitUpdate, hop_limit_update::TARGET_INTERVAL
    }
};

impl HopLimitUpdate {
    fn handle_hop_limit_update_packet(
        &mut self,
        requested_hop_limit: u8,
        now: Time,
    ) {
        if requested_hop_limit < self.hop_limit {
            return
        }

        // todo!("replave with with Welford algo, https://www.johndcook.com/blog/standard_deviation/ {:?}", {
        // update HLU rate satistics
        let current_interval = now - self.time_of_last_hlu_received;

        let diff = current_interval.abs_diff(self.hlu_mean_interval);

        let n1 = (HLU_SMOOTHING_DENOMINATOR - HLU_SMOOTHING_NUMERATOR) * self.hlu_variance as u64;
        let n2 = HLU_SMOOTHING_NUMERATOR * diff;
        let n3 = (n1 * HLU_SMOOTHING_DENOMINATOR) + (n2 * HLU_SMOOTHING_DENOMINATOR);
        if let Ok(x) = (n3 / (HLU_SMOOTHING_DENOMINATOR * HLU_SMOOTHING_DENOMINATOR)).try_into() {
            self.hlu_variance = x;
        }

        // update midmight
        if 
            // if the least recaives HLU was the precessor to our heartbead
            self.time_of_last_hlu_broadcast > self.time_of_last_hlu_received 
            && 
            // and the successor is not more that 4 mean intervals after precessor. 
            // 1 is when we expt use to heat beat then 2 is when we excpt our succesor 
            // but more that 4 and we assumes we just missed the HLU so don't update
            now <= self.time_of_last_hlu_received + (self.hlu_mean_interval * 4)
        {
            let midpoint = (self.time_of_last_hlu_received + now) / 2;

            let local_time = ((midpoint + TARGET_INTERVAL) - self.midnight) % (TARGET_INTERVAL * 2);
 
            let x = (((self.midnight + TARGET_INTERVAL) * 9) + local_time) / 10;
            self.midnight = x % TARGET_INTERVAL
        }
 
        self.time_of_last_hlu_received = now;
        if requested_hop_limit > self.hop_limit {
            // update hop_limit
            self.hop_limit = requested_hop_limit;
            self.ready_for_heartbeat = true;
        }
    }
}