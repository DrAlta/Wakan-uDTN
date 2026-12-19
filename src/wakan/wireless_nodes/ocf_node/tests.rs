use std::rc::Rc;

use crate::{
    wakan::{
        modules::ocf::OcfConfig,
        wireless_nodes::{OcfControlPlanePacket, OcfMulePacket, OcfNode},
    },
    wakan_sim::{NodeId, Radio, WirelessNode},
};

#[test]
fn test_ocf_sim_node_generic_radio_traits() {
    let cfg = OcfConfig {
        beacon_interval: 2,
        ..Default::default()
    };
    let mut n1 = OcfNode::with_numeric_id(NodeId::from(1_u32), 1, cfg.clone());
    let mut n2 = OcfNode::with_numeric_id(NodeId::from(2_u32), 2, cfg);

    // Tick 0: both nodes emit LoRa beacons on Radio 0; Radio 1 (mule) stays silent
    n1.tick(0).unwrap();
    n2.tick(0).unwrap();

    let ctrl_1 = <OcfNode as Radio<OcfControlPlanePacket, 0>>::drain_tx(&mut n1).unwrap();
    let mule_1 = <OcfNode as Radio<OcfMulePacket, 1>>::drain_tx(&mut n1).unwrap();
    assert_eq!(ctrl_1.len(), 1);
    assert!(mule_1.is_empty());

    // Deliver n1's beacon to n2 via Radio 0
    let rx_batch = ctrl_1
        .into_iter()
        .map(|tx| (tx.when, Rc::new(tx.packet)))
        .collect();
    <OcfNode as Radio<OcfControlPlanePacket, 0>>::queue_rx(&mut n2, rx_batch).unwrap();
    n2.tick(1).unwrap();
}
