#![allow(dead_code)]
use crate::wakan::{
    Time, wireless_nodes::distributed_dict_node::{
        HopLimitUpdate, hop_limit_update::TARGET_INTERVAL
    }
};

impl HopLimitUpdate {
    pub fn ready_to_beat(&self, now: Time)->bool {
        self.ready_for_heartbeat || {
            let next_strike = now + TARGET_INTERVAL + self.midnight;
            let time_waited = now - self.time_of_last_hlu_received;
            next_strike - time_waited > now
        }
    }
}