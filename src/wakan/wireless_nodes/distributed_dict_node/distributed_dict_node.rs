use std::rc::Rc;

use crate::wakan::wireless_nodes::distributed_dict_node::{DistributedDict, DistributedDictPacket};
use crate::wakan::{NodeId, Radio, RecievedTime, Time, Transmission, WirelessNode};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DistributedDictNode {
    // sim state
    pub(super) id: NodeId,
    pub(super) distributed_dict: DistributedDict,
}
impl WirelessNode<DistributedDictPacket> for DistributedDictNode {
    fn tick(
        &mut self,
        now: Time,
        recieved_packets: Vec<(RecievedTime, Rc<DistributedDictPacket>, Radio)>,
    ) -> Result<Vec<Transmission<DistributedDictPacket>>, String> {
        println!("tick: now={now}");
        let transmissions = Vec::new();

        for (_, packet, _) in recieved_packets.into_iter() {
            match packet.as_ref() {
                DistributedDictPacket::Hello { source:_ } => todo!(),
            }
        }

        Ok(transmissions)
    }

    fn new(id: NodeId) -> Self {
        DistributedDictNode {
            distributed_dict: DistributedDict::new(id.0.into()),
            id,
        }
    }
}