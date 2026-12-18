use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use crate::wakan_sim::{NodeId, NodeStatus, Radio, RecievedTime, Time, Transmission, WirelessNode};

use super::super::modules::ocf::{OcfConfig, OcfControlPlanePacket, OcfMulePacket, OcfRouter};

/// Simulator node wrapping `OcfRouter` with generic `const RADIO_ID: usize`
/// implementations for both `OcfControlPlanePacket` and `OcfMulePacket`.
#[derive(Debug, Clone)]
pub struct OcfNode {
    pub id: NodeId,
    pub router: OcfRouter,
    cfg: OcfConfig,

    // Separate typed inboxes and outbound queues per plane
    ctrl_rx: Vec<OcfControlPlanePacket>,
    mule_rx: Vec<OcfMulePacket>,
    ctrl_tx: Vec<Transmission<OcfControlPlanePacket>>,
    mule_tx: Vec<Transmission<OcfMulePacket>>,

    // Active control-plane neighbors inferred from received control frames
    ctrl_neighbors: HashMap<NodeId, Time>,
}

impl OcfNode {
    pub fn with_numeric_id(id: NodeId, id_u64: u64, config: OcfConfig) -> Self {
        Self {
            id: id.clone(),
            router: OcfRouter::new(id, id_u64, config.clone()),
            cfg: config,
            ctrl_rx: Vec::new(),
            mule_rx: Vec::new(),
            ctrl_tx: Vec::new(),
            mule_tx: Vec::new(),
            ctrl_neighbors: HashMap::new(),
        }
    }

    fn hash_node_id(id: &NodeId) -> u64 {
        let mut hasher = DefaultHasher::new();
        id.hash(&mut hasher);
        hasher.finish()
    }
}

/// Note: If `WirelessNode` is instantiated for `OcfControlPlanePacket`, this drives
/// both planes each tick while exposing typed `Radio` impls for any `RADIO_ID`.
impl WirelessNode<OcfControlPlanePacket, OcfConfig> for OcfNode {
    fn new(id: NodeId, config: OcfConfig) -> Self {
        let id_u64 = Self::hash_node_id(&id);
        Self::with_numeric_id(id, id_u64, config)
    }

    fn tick(&mut self, now: Time) -> Result<NodeStatus, String> {
        let timeout = self.cfg.link_timeout;
        self.ctrl_neighbors
            .retain(|_, last_seen| now.saturating_sub(*last_seen) <= timeout);

        let visible_ctrl: HashSet<NodeId> = self.ctrl_neighbors.keys().cloned().collect();
        let in_ctrl = std::mem::take(&mut self.ctrl_rx);
        let in_mule = std::mem::take(&mut self.mule_rx);

        let (out_ctrl, out_mule) = self.router.tick(now, in_ctrl, in_mule, &visible_ctrl);
        self.ctrl_tx.extend(out_ctrl);
        self.mule_tx.extend(out_mule);

        Ok(NodeStatus::default())
    }
}

impl<const RADIO_ID: usize> Radio<OcfControlPlanePacket, RADIO_ID> for OcfNode {
    fn queue_rx(
        &mut self,
        recieved_packets: Vec<(RecievedTime, Rc<OcfControlPlanePacket>)>,
    ) -> Result<(), String> {
        for (rx_time, pkt_rc) in recieved_packets {
            let pkt = (*pkt_rc).clone();
            let sender = pkt.sender().clone();
            if sender != self.id {
                self.ctrl_neighbors.insert(sender, rx_time);
            }
            self.ctrl_rx.push(pkt);
        }
        Ok(())
    }

    fn drain_tx(&mut self) -> Result<Vec<Transmission<OcfControlPlanePacket>>, String> {
        Ok(std::mem::take(&mut self.ctrl_tx))
    }
}

impl<const RADIO_ID: usize> Radio<OcfMulePacket, RADIO_ID> for OcfNode {
    fn queue_rx(
        &mut self,
        recieved_packets: Vec<(RecievedTime, Rc<OcfMulePacket>)>,
    ) -> Result<(), String> {
        for (_rx_time, pkt_rc) in recieved_packets {
            if self.router.is_wifi_awake() {
                self.mule_rx.push((*pkt_rc).clone());
            }
        }
        Ok(())
    }

    fn drain_tx(&mut self) -> Result<Vec<Transmission<OcfMulePacket>>, String> {
        Ok(std::mem::take(&mut self.mule_tx))
    }
}

#[cfg(test)]
mod tests;
