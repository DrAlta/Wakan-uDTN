#![allow(dead_code)]
use crate::wakan::{
    wireless_nodes::distributed_dict_node::HopLimitUpdate,
    Time,
};

impl HopLimitUpdate {
    pub fn ready_to_beat(&self, now: Time) -> bool {
        now >= self.time_of_next_beacon
    }
}
