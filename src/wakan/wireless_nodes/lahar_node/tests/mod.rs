use super::*;
use crate::wakan::modules::lahar_routing::MIN_BEACON_INTERVAL;
use crate::wakan::WirelessNode;
use crate::wakan_sim::{NodeId, Radio};
#[test]
fn distributed_dict_node_initial_hlu_broadcast() {
    let mut node = LaharNode::new(NodeId(1));
    let transmissions = node.tick(0, Vec::new()).unwrap();
    assert_eq!(transmissions.len(), 1);
    let packet = &transmissions[0].packet;
    assert_eq!(transmissions[0].when, 1);
    assert_eq!(transmissions[0].radio, Radio::from(0));
    assert_eq!(
        packet,
        &LaharPacket::HopLimitUpdate {
            requested_hop_limit: 1
        }
    );
}

#[test]
fn distributed_dict_node_scheduled_hlu_broadcast() {
    let mut node = LaharNode::new(NodeId(1));
    let _ = node.tick(0, Vec::new()).unwrap();
    let transmissions = node.tick(MIN_BEACON_INTERVAL + 1, Vec::new()).unwrap();
    let x = node.lahar_routing;
    println!("{x:#?}");
    println!("{MIN_BEACON_INTERVAL}");
    assert_eq!(transmissions.len(), 1);
    assert_eq!(transmissions[0].when, MIN_BEACON_INTERVAL + 2);
    assert_eq!(
        transmissions[0].packet,
        LaharPacket::HopLimitUpdate {
            requested_hop_limit: 1
        }
    );
}
