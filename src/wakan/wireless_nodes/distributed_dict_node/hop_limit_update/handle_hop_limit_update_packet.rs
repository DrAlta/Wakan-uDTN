#![allow(dead_code)]
use crate::wakan::{
    wireless_nodes::distributed_dict_node::HopLimitUpdate,
    Time,
};

impl HopLimitUpdate {
    fn handle_hop_limit_update_packet(&mut self, requested_hop_limit: u8, now: Time) {
        if requested_hop_limit < self.hop_limit {
            return;
        }
        self.beacon_throttling.handle_beacon(now);
        if requested_hop_limit > self.hop_limit {
            // update hop_limit
            self.hop_limit = requested_hop_limit;
            self.beacon_throttling.set_time_of_next_beacon(now);
        }
    }
}
