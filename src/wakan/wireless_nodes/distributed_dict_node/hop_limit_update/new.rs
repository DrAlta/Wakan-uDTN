use crate::wakan::{modules::BeaconThrottling, wireless_nodes::distributed_dict_node::{DEFAULT_HOP_LIMIT, HopLimitUpdate}};

impl HopLimitUpdate {
    pub fn new() -> Self {
        Self {
            hop_limit: DEFAULT_HOP_LIMIT,
            beacon_throttling: BeaconThrottling::new(),
        }
    }
}
