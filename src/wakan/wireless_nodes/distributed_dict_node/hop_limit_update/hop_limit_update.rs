use crate::wakan::{modules::BeaconThrottling, wireless_nodes::distributed_dict_node::hop_limit_update::{MIN_BEACON_INTERVAL, TARGET_INTERVAL}};

pub struct HopLimitUpdate {
    // The current maximum number of hops for discovery messages.
    pub(super) hop_limit: u8,
    pub(super) beacon_throttling: BeaconThrottling<TARGET_INTERVAL, MIN_BEACON_INTERVAL>,
}
