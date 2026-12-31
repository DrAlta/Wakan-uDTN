use crate::wakan_sim::{node_interface::NodeStatus, NodeId, Time};

pub trait WirelessNode<Packet, Config> {
    fn tick(&mut self, now: Time) -> Result<NodeStatus, String>;
    fn new(id: NodeId, config: Config) -> Self;
}
