//! rename this `LaharRouting`  and call it "Laharing"
/*
Node State (All Nodes):
* unique_id: A unique identifier.
* local_neighborhood: A list of one-hop neighbors.
* hop_limit: The current maximum number of hops for discovery messages.
* last_hl_heartbeat_time: Timestamp of the last received HLU packet that either increased or confirmed the hop_limit.
* last_hl_broadcast_time: Timestamp of the last time this node broadcast an HLU packet.
* hl_mean_interval: EMA of receiving HLU packet that either increased or confirmed the hop_limit
* hl_variance: EMA of the squared differences from the mean.

== Hop Limit Update (HLU) Mechanism==
The HLU packet is the core of the adaptive discovery process.
HLU Packet Content: Contains the requested hop_limit.
* Rebroadcast Logic: When a node N receives an HLU:
** Higher hop_limit: N updates its hop_limit, last_hl_heartbeat_time, and EMA statistics, sets  to now, and schedules a broadcasts of a HLU. It also updates last_hl_broadcast_time.
** Same hop_limit: N updates its EMA statistics, and last_hl_heartbeat_time. It then checks if the time since its own last_hl_broadcast_time exceeds a percentile-based threshold. If so, N schedules the broadcasts a HLU.
** Lower hop_limit: N ignores the packet.

==Hop Limit Update broadcast==
when a node has a HLU scheduled it looks for a opening in the bandwidth utilization, mechanism TBD, then broadcast a HLU with a hop_limit 1 less that the nodes hop_limit, it then updates last_hl_broadcast_time.

==Adaptive Hop Limit Decay and Refresh==
* Probabilistic Decay: A node decrements its hop_limit if the time since its last_hl_heartbeat_time exceeds a high percentile (e.g., 99th) of the EMA-derived inter-arrival time distribution.
* EMA Refined for Relevancy: The EMA is calculated only on HLU packets that reinforce or increase the current hop_limit.
* Proactive Refresh: The last_hl_broadcast_time is used to trigger a refresh of the local hop limit when needed, based on a lower percentile threshold.


*/
use crate::wakan_sim::Time;

mod handle_hop_limit_update_packet;
mod lahar_routing;
pub use lahar_routing::LaharRouting;
mod new;
mod ready_to_beat;

#[cfg(test)]
mod tests;

pub const DEFAULT_HOP_LIMIT: u8 = 2;

pub const TARGET_INTERVAL: Time = 4 * 60 * 60 * 1000; // every 4 hours
pub const MIN_BEACON_INTERVAL: Time = 4 * 60 * 60 * 1000; // every 4 hours
