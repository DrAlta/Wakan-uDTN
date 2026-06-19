use super::super::{LocalMinimumClusterConfig, LocalMinimumClusterNode, LocalMinimumClusterPacket};
use crate::frontends::cluster_sim;
use crate::wakan_sim::{Frontend, WakamSim};

impl Frontend
    for WakamSim<LocalMinimumClusterPacket, LocalMinimumClusterNode, LocalMinimumClusterConfig>
{
    type Settings = (f32, f32, f32);
    const SETTINGS: Self::Settings = (7.0, 10.0, 0.0);
    async fn tick_sim(&mut self) {
        let (arrow_head_size, node_size, time_per_tick) = Self::SETTINGS;
        cluster_sim::tick_sim::<
            u64,
            LocalMinimumClusterPacket,
            LocalMinimumClusterNode,
            LocalMinimumClusterConfig,
        >(arrow_head_size, node_size, time_per_tick, self)
        .await
    }
}
