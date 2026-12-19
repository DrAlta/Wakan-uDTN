use std::rc::Rc;

use qol::logy;

use crate::wakan_sim::{NodeId, NodeStatus, Radio, RecievedTime, Time, Transmission, WirelessNode};

use super::{BeepyConfig, BeepyPacket};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BeepyNode {
    id: NodeId,
    count: u8,
    recieved_packets: Vec<(RecievedTime, Rc<BeepyPacket>)>,
    now: Time,
}
impl BeepyNode {
    fn send(&mut self, now: Time) -> Result<Vec<Transmission<BeepyPacket>>, String> {
        let count = self.count;
        self.count = self.count.wrapping_add(1);
        Ok(vec![Transmission::new(
            now + 1 + (count as Time % 8),
            BeepyPacket::new(self.id.clone(), count),
        )])
    }
}
impl WirelessNode<BeepyPacket, BeepyConfig> for BeepyNode {
    fn tick(&mut self, now: Time) -> Result<NodeStatus, String> {
        self.now = now;
        Ok(())
    }

    fn new(id: NodeId, _config: BeepyConfig) -> Self {
        Self {
            id,
            count: 0,
            recieved_packets: Vec::new(),
            now: 0,
        }
    }
}
impl<const RADIO_ID: usize> Radio<BeepyPacket, RADIO_ID> for BeepyNode {
    fn queue_rx(
        &mut self,
        mut recieved_packets: Vec<(RecievedTime, Rc<BeepyPacket>)>,
    ) -> Result<(), String> {
        self.recieved_packets.append(&mut recieved_packets);
        Ok(())
    }

    fn drain_tx(&mut self) -> Result<Vec<Transmission<BeepyPacket>>, String> {
        if self.recieved_packets.is_empty() {
            if self.now == 0 && self.id.0 == 1 {
                logy!("trace-beepy-node", "we are node 0 and now == 0");
                self.send(self.now)
            } else {
                Ok(Vec::new())
            }
        } else {
            logy!("trace-beepy-node", "recieved_packets not empty");
            self.send(self.now)
        }
    }
}
