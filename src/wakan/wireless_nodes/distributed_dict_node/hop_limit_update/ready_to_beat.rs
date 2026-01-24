#![allow(dead_code)]
use crate::wakan::{
    wireless_nodes::distributed_dict_node::HopLimitUpdate,
    Time,
};

impl HopLimitUpdate {
    pub fn ready_to_beat(&self, now: Time) -> bool {
        self.beacon_throttling.ready_to_beat(now)
    }
}
