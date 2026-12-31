use std::collections::{HashMap, HashSet};

use crate::{
    wakan::modules::frac_min_hash::FracMinHashId,
    wakan_sim::{NodeId, Time},
};

use super::{BundleTarget, OcfConfig, OcfControlPlanePacket, OcfMulePacket, OcfRouter};

/// Dual-radio network test harness simulating separate LoRa (control) and Wi-Fi (mule/data)
/// visibility graphs and packet delivery times.
struct DualRadioSim {
    nodes: HashMap<u64, OcfRouter<FracMinHashId>>,
    node_ids: HashMap<u64, NodeId>,
    lora_vis: HashMap<u64, HashSet<u64>>,
    wifi_vis: HashMap<u64, HashSet<u64>>,
    ctrl_in_flight: Vec<(Time, u64, OcfControlPlanePacket<FracMinHashId>)>,
    mule_in_flight: Vec<(Time, u64, OcfMulePacket<FracMinHashId>)>,
}

impl DualRadioSim {
    fn new() -> Self {
        Self {
            nodes: HashMap::new(),
            node_ids: HashMap::new(),
            lora_vis: HashMap::new(),
            wifi_vis: HashMap::new(),
            ctrl_in_flight: Vec::new(),
            mule_in_flight: Vec::new(),
        }
    }

    fn add_node(&mut self, id_u64: u64, cfg: OcfConfig) {
        let nid = NodeId::from(id_u64 as u32);
        self.node_ids.insert(id_u64, nid.clone());
        self.nodes.insert(id_u64, OcfRouter::new(nid, id_u64, cfg));
    }

    fn connect_lora(&mut self, a: u64, b: u64) {
        self.lora_vis.entry(a).or_default().insert(b);
        self.lora_vis.entry(b).or_default().insert(a);
    }

    fn disconnect_lora(&mut self, a: u64, b: u64) {
        if let Some(s) = self.lora_vis.get_mut(&a) {
            s.remove(&b);
        }
        if let Some(s) = self.lora_vis.get_mut(&b) {
            s.remove(&a);
        }
    }

    fn connect_wifi(&mut self, a: u64, b: u64) {
        self.wifi_vis.entry(a).or_default().insert(b);
        self.wifi_vis.entry(b).or_default().insert(a);
    }

    fn disconnect_wifi(&mut self, a: u64, b: u64) {
        if let Some(s) = self.wifi_vis.get_mut(&a) {
            s.remove(&b);
        }
        if let Some(s) = self.wifi_vis.get_mut(&b) {
            s.remove(&a);
        }
    }

    fn step(&mut self, now: Time) -> (usize, usize) {
        let mut lora_pkts_sent = 0;
        let mut wifi_pkts_sent = 0;

        let mut ready_ctrl: HashMap<u64, Vec<OcfControlPlanePacket<FracMinHashId>>> =
            HashMap::new();
        self.ctrl_in_flight.retain(|(deliver_at, dst, pkt)| {
            if *deliver_at <= now {
                ready_ctrl.entry(*dst).or_default().push(pkt.clone());
                false
            } else {
                true
            }
        });

        let mut ready_mule: HashMap<u64, Vec<OcfMulePacket<FracMinHashId>>> = HashMap::new();
        self.mule_in_flight.retain(|(deliver_at, dst, pkt)| {
            if *deliver_at <= now {
                ready_mule.entry(*dst).or_default().push(pkt.clone());
                false
            } else {
                true
            }
        });

        let ids: Vec<u64> = self.nodes.keys().copied().collect();
        for id in ids {
            let in_ctrl = ready_ctrl.remove(&id).unwrap_or_default();
            let in_mule = ready_mule.remove(&id).unwrap_or_default();
            let visible_lora: HashSet<NodeId> = self
                .lora_vis
                .get(&id)
                .into_iter()
                .flatten()
                .filter_map(|peer| self.node_ids.get(peer).cloned())
                .collect();

            let (ctrl_txs, mule_txs) =
                self.nodes
                    .get_mut(&id)
                    .unwrap()
                    .tick(now, in_ctrl, in_mule, &visible_lora);

            lora_pkts_sent += ctrl_txs.len();
            wifi_pkts_sent += mule_txs.len();

            let lora_peers = self.lora_vis.get(&id).cloned().unwrap_or_default();
            for tx in ctrl_txs {
                for peer in &lora_peers {
                    self.ctrl_in_flight
                        .push((tx.when, *peer, tx.packet.clone()));
                }
            }

            let wifi_peers = self.wifi_vis.get(&id).cloned().unwrap_or_default();
            for tx in mule_txs {
                for peer in &wifi_peers {
                    self.mule_in_flight
                        .push((tx.when, *peer, tx.packet.clone()));
                }
            }
        }

        (lora_pkts_sent, wifi_pkts_sent)
    }
}

#[test]
fn test_wifi_stays_asleep_during_idle_encounters() {
    let mut sim = DualRadioSim::new();
    let cfg = OcfConfig {
        beacon_interval: 3,
        ..Default::default()
    };

    sim.add_node(1, cfg.clone());
    sim.add_node(2, cfg);
    sim.connect_lora(1, 2);
    sim.connect_wifi(1, 2);

    let mut total_lora = 0;
    let mut total_wifi = 0;

    // Nodes meet with NO bundles to route: LoRa beacons run, Wi-Fi stays completely off
    for t in 0..15 {
        let (lora, wifi) = sim.step(t);
        total_lora += lora;
        total_wifi += wifi;
        assert!(!sim.nodes[&1].is_wifi_awake());
        assert!(!sim.nodes[&2].is_wifi_awake());
    }

    assert!(total_lora > 0, "expected LoRa control beacons");
    assert_eq!(total_wifi, 0, "expected zero Wi-Fi packets when idle");
}

#[test]
fn test_forged_wifi_delivery_for_direct_node_and_pubsub_clique() {
    let mut sim = DualRadioSim::new();
    let cfg = OcfConfig {
        beacon_interval: 2,
        ..Default::default()
    };

    sim.add_node(1, cfg.clone());
    sim.add_node(2, cfg.clone());
    sim.add_node(3, cfg);

    // Node 3 subscribes to pub/sub topic 77
    sim.nodes.get_mut(&3).unwrap().subscribe(77);

    sim.connect_lora(1, 2);
    sim.connect_lora(1, 3);
    sim.connect_wifi(1, 2);
    sim.connect_wifi(1, 3);

    // Initial beacons discover neighbors and topic subscriptions
    for t in 0..4 {
        sim.step(t);
    }

    // Node 1 creates one direct bundle for Node 2 and one pub/sub bundle for Topic 77
    let _b_node = sim
        .nodes
        .get_mut(&1)
        .unwrap()
        .create_bundle(4, BundleTarget::Node(2), 1024);
    let _b_topic = sim
        .nodes
        .get_mut(&1)
        .unwrap()
        .create_bundle(4, BundleTarget::Topic(77), 2048);

    let mut wifi_frames = 0;
    for t in 4..15 {
        let (_, wifi) = sim.step(t);
        wifi_frames += wifi;
    }

    assert!(wifi_frames >= 2, "expected forged Wi-Fi data + ack frames");
    // Both transfers completed and Wi-Fi went back to sleep
    assert!(!sim.nodes[&1].is_wifi_awake());
    assert!(!sim.nodes[&2].is_wifi_awake());
    assert!(!sim.nodes[&3].is_wifi_awake());
}

#[test]
fn test_multihop_cooperative_bidding_and_delivery_receipt_despawn() {
    let mut sim = DualRadioSim::new();
    let cfg = OcfConfig {
        beacon_interval: 2,
        link_timeout: 5,
        forge_threshold: 0.01,
        ..Default::default()
    };

    // Node 1 (Source), Node 2 (Mule), Node 3 (Destination)
    sim.add_node(1, cfg.clone());
    sim.add_node(2, cfg.clone());
    sim.add_node(3, cfg);

    // Phase 1 (t = 0..10): Mule (2) and Destination (3) meet in a Conflu, then separate
    sim.connect_lora(2, 3);
    sim.connect_wifi(2, 3);
    for t in 0..8 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 3);
    sim.disconnect_wifi(2, 3);

    // Advance past link_timeout so Mule (2) finalizes its Conflu and records meeting Node 3
    for t in 8..16 {
        sim.step(t);
    }

    // Phase 2 (t = 16..30): Source (1) has a bundle for Node 3 and meets Mule (2)
    let _bundle = sim
        .nodes
        .get_mut(&1)
        .unwrap()
        .create_bundle(16, BundleTarget::Node(3), 4096);

    sim.connect_lora(1, 2);
    sim.connect_wifi(1, 2);
    for t in 16..28 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 2);
    sim.disconnect_wifi(1, 2);

    // Phase 3 (t = 28..42): Mule (2) reconnects with Destination (3) and delivers the bundle
    sim.connect_lora(2, 3);
    sim.connect_wifi(2, 3);
    for t in 28..42 {
        sim.step(t);
    }

    // Verify Wi-Fi is back asleep on all nodes after end-to-end delivery
    assert!(!sim.nodes[&1].is_wifi_awake());
    assert!(!sim.nodes[&2].is_wifi_awake());
    assert!(!sim.nodes[&3].is_wifi_awake());
}

#[test]
fn test_proactive_contact_forging_from_lora_beacon_trail() {
    let mut sim = DualRadioSim::new();
    let cfg = OcfConfig {
        beacon_interval: 2,
        link_timeout: 4,
        forge_threshold: 0.04,
        ..Default::default()
    };

    // Node 1 (Source), Node 2 (Mule), Nodes 3 & 4 (Topic 99 Subscribers)
    sim.add_node(1, cfg.clone());
    sim.add_node(2, cfg.clone());
    sim.add_node(3, cfg.clone());
    sim.add_node(4, cfg);

    sim.nodes.get_mut(&3).unwrap().subscribe(99);
    sim.nodes.get_mut(&4).unwrap().subscribe(99);

    // Phase 1 (t = 0..12): Source (1) meets Subscribers (3, 4), settles Conflu, then departs
    sim.connect_lora(1, 3);
    sim.connect_lora(1, 4);
    sim.connect_lora(3, 4);
    for t in 0..6 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 3);
    sim.disconnect_lora(1, 4);
    sim.disconnect_lora(3, 4);
    for t in 6..12 {
        sim.step(t);
    }

    // Phase 2 (t = 12..24): Mule (2) visits Subscribers (3, 4), settles Conflu, then departs
    sim.connect_lora(2, 3);
    sim.connect_lora(2, 4);
    sim.connect_lora(3, 4);
    for t in 12..18 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 3);
    sim.disconnect_lora(2, 4);
    sim.disconnect_lora(3, 4);
    for t in 18..24 {
        sim.step(t);
    }

    // Phase 3 (t = 24..34): Source (1) creates a Topic 99 bundle and encounters Mule (2).
    // Mule's LoRaBeacon trail yields P(>= 1 subscriber) >= forge_threshold -> Source proactively forges Wi-Fi!
    let _topic_bundle =
        sim.nodes
            .get_mut(&1)
            .unwrap()
            .create_bundle(24, BundleTarget::Topic(99), 2048);

    sim.connect_lora(1, 2);
    sim.connect_wifi(1, 2);

    let mut wifi_frames = 0;
    for t in 24..34 {
        let (_, wifi) = sim.step(t);
        wifi_frames += wifi;
    }

    assert!(
        wifi_frames >= 2,
        "expected proactive Wi-Fi transfer triggered by P(>= 1 subscriber) on Mule's LoRaBeacon trail"
    );
    assert!(!sim.nodes[&1].is_wifi_awake());
    assert!(!sim.nodes[&2].is_wifi_awake());
}
#[test]
fn test_asymmetric_clique_containment_in_large_crowd() {
    let mut sim = DualRadioSim::new();
    let cfg = OcfConfig {
        beacon_interval: 2,
        link_timeout: 4,
        forge_threshold: 0.04,
        ..Default::default()
    };

    // Node 1 (Source), Node 2 (Mule), Nodes 3 & 5 (Topic 55 Subscribers),
    // Nodes 20 & 21 (Transit neighbors), Nodes 10..=18 (Bystanders)
    for id in [1, 2, 3, 5, 20, 21].into_iter().chain(10..=18) {
        sim.add_node(id, cfg.clone());
    }
    sim.nodes.get_mut(&3).unwrap().subscribe(55);
    sim.nodes.get_mut(&5).unwrap().subscribe(55);

    // Phase 1a: Source (1) meets Subscribers (3, 5) in a small clique session, then departs
    for a in [1, 3, 5] {
        for b in [1, 3, 5] {
            if a < b {
                sim.connect_lora(a, b);
            }
        }
    }
    for t in 0..6 {
        sim.step(t);
    }
    for a in [1, 3, 5] {
        for b in [1, 3, 5] {
            if a < b {
                sim.disconnect_lora(a, b);
            }
        }
    }
    for t in 6..11 {
        sim.step(t);
    }

    // Phase 1b & 1c: Source (1) moves through two unrelated transit Conflus (Node 20, then Node 21)
    sim.connect_lora(1, 20);
    for t in 11..16 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 20);
    for t in 16..21 {
        sim.step(t);
    }

    sim.connect_lora(1, 21);
    for t in 21..26 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 21);
    for t in 26..31 {
        sim.step(t);
    }

    // Phase 2: Mule (2) visits a 12-node crowd containing Subscribers (3, 5) + 9 bystanders (10..=18)
    let crowd: Vec<u64> = [2, 3, 5].into_iter().chain(10..=18).collect();
    for (i, &a) in crowd.iter().enumerate() {
        for &b in &crowd[i + 1..] {
            sim.connect_lora(a, b);
        }
    }
    for t in 31..37 {
        sim.step(t);
    }
    for (i, &a) in crowd.iter().enumerate() {
        for &b in &crowd[i + 1..] {
            sim.disconnect_lora(a, b);
        }
    }
    for t in 37..42 {
        sim.step(t);
    }

    // Phase 3: Source (1) meets Mule (2) with a Topic 55 bundle.
    // FracMinHash containment detects the subscriber subset inside the 12-node crowd and forges Wi-Fi!
    sim.nodes
        .get_mut(&1)
        .unwrap()
        .create_bundle(42, BundleTarget::Topic(55), 2048);

    sim.connect_lora(1, 2);
    sim.connect_wifi(1, 2);

    let mut wifi_frames = 0;
    for t in 42..52 {
        let (_, wifi) = sim.step(t);
        wifi_frames += wifi;
    }

    assert!(
        wifi_frames >= 2,
        "expected proactive Wi-Fi forging via asymmetric FracMinHash containment"
    );
    assert!(!sim.nodes[&1].is_wifi_awake());
    assert!(!sim.nodes[&2].is_wifi_awake());
}
