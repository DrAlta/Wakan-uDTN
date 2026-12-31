pub mod graph;
pub use graph::Graph;
mod node;
pub use node::Node;
mod node_id;
pub use node_id::NodeId;
mod node_interface;
pub use node_interface::{NodeStatus, Radio, WirelessNode};
mod raw_node;
pub use raw_node::RawNode;
mod traits;
pub use traits::{Cluster, Frontend, Parent};
mod wakan_sim;
pub use wakan_sim::WakamSim;

mod transmission;
pub use transmission::Transmission;

pub const SIM_SIZE: usize = 25;

pub type Time = u64;

pub type RecievedTime = Time;
pub type ScheduledTransmitionTime = Time;

/// This is the signature of the API to Scedual a PAcket for TRansmition
pub fn schedule_transmission<Packet, const RADIO_ID: usize>(
    // time comes fist as it is less stable than packet which could be attemtped to be transmitter at multiple times
    when_to_transmit: ScheduledTransmitionTime,
    packet: Packet,
) -> Result<(), Packet> {
    let _ = when_to_transmit;
    let _ = packet;
    todo!()
}
