use std::rc::Rc;

use crate::wakan::modules::lahar_routing::LaharRouting;
use crate::wakan::wireless_nodes::lahar_node::LaharPacket;
use crate::wakan_sim::{NodeId, Radio, RecievedTime, Time, Transmission, WirelessNode};

use super::LaharConfig;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LaharNode {
    // sim state
    pub(super) id: NodeId,
    pub(super) lahar_routing: LaharRouting,
    pub(super) need_to_broadcast_hlu: bool,
}
impl WirelessNode<LaharPacket, LaharConfig> for LaharNode {
    fn tick(
        &mut self,
        now: Time,
        recieved_packets: Vec<(RecievedTime, Rc<LaharPacket>, Radio)>,
    ) -> Result<Vec<Transmission<LaharPacket>>, String> {
        println!("tick: now={now}");
        let mut transmissions = Vec::new();

        for (_, packet, _) in recieved_packets.into_iter() {
            match packet.as_ref() {
                LaharPacket::HopLimitUpdate {
                    requested_hop_limit,
                } => {
                    self.lahar_routing
                        .handle_hop_limit_update_packet(*requested_hop_limit, now);
                }
            }
        }

        if self.need_to_broadcast_hlu {
            self.need_to_broadcast_hlu = false;
            let requested_hop_limit = self.lahar_routing.hop_limit().saturating_sub(1).max(1);
            send_hop_limit_update_packet(
                now,
                requested_hop_limit,
                &mut transmissions,
                &mut self.lahar_routing,
                0.into(),
            )
        } else if self.lahar_routing.ready_to_beat(now) {
            let requested_hop_limit = self.lahar_routing.hop_limit().saturating_sub(1);
            if requested_hop_limit > 0 {
                send_hop_limit_update_packet(
                    now,
                    requested_hop_limit,
                    &mut transmissions,
                    &mut self.lahar_routing,
                    0.into(),
                )
            }
        }

        Ok(transmissions)
    }

    fn new(id: NodeId, _config: LaharConfig) -> Self {
        LaharNode {
            id,
            lahar_routing: LaharRouting::new(),
            need_to_broadcast_hlu: true,
        }
    }
}

fn send_hop_limit_update_packet(
    now: Time,
    requested_hop_limit: u8,
    transmissions: &mut Vec<Transmission<LaharPacket>>,
    lahar_routing: &mut LaharRouting,
    radio: Radio,
) {
    transmissions.push(Transmission::new(
        now + 1,
        LaharPacket::HopLimitUpdate {
            requested_hop_limit,
        },
        radio,
    ));
    lahar_routing.compute_time_of_next_beacon();
}
