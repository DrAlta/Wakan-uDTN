use crate::{Welford, wakan::wireless_nodes::distributed_dict_node::{DEFAULT_HOP_LIMIT, HopLimitUpdate, hop_limit_update::TARGET_INTERVAL}};

impl HopLimitUpdate {
    pub fn new() -> Self {
        Self {
            hop_limit: DEFAULT_HOP_LIMIT,
            time_of_last_hlu_received: 0,
            time_of_last_hlu_broadcast: 0,
            hlu_interval_welford: Welford::new(),
            midnight: 0,
            adjusted_beacon_interval: TARGET_INTERVAL,
            time_of_next_beacon: 0,
        }
    }
}
