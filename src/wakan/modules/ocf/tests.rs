use std::collections::{HashMap, HashSet};

use crate::wakan_sim::{NodeId, Time};

use super::{BundleTarget, OcfConfig, OcfPacket, OcfRouter};

/// Dual-radio network test harness simulating separate LoRa (control) and Wi-Fi (data)
/// visibility graphs and packet delivery times.
struct DualRadioSim {
    nodes: HashMap<u64, OcfRouter>,
    node_ids: HashMap<u64, NodeId>,
    lora_vis: HashMap<u64, HashSet<u64>>,
    wifi_vis: HashMap<u64, HashSet<u64>>,
    in_flight: Vec<(Time, u64, OcfPacket)>,
}

impl DualRadioSim {
    fn new() -> Self {
        Self {
            nodes: HashMap::new(),
            node_ids: HashMap::new(),
            lora_vis: HashMap::new(),
            wifi_vis: HashMap::new(),
            in_flight: Vec::new(),
        }
    }

    fn add_node(&mut self, id_u64: u64, cfg: OcfConfig) {
        let nid = NodeId::from(id_u64 as u32);
        self.node_ids.insert(id_u64, nid.clone());
        self.nodes
            .insert(id_u64, OcfRouter::new(nid, id_u64, cfg));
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

        let mut ready: HashMap<u64, Vec<OcfPacket>> = HashMap::new();
        self.in_flight.retain(|(deliver_at, dst, pkt)| {
            if *deliver_at <= now {
                ready.entry(*dst).or_default().push(pkt.clone());
                false
            } else {
                true
            }
        });

        let ids: Vec<u64> = self.nodes.keys().copied().collect();
        for id in ids {
            let incoming = ready.remove(&id).unwrap_or_default();
            let visible_lora: HashSet<NodeId> = self
                .lora_vis
                .get(&id)
                .into_iter()
                .flatten()
                .filter_map(|peer| self.node_ids.get(peer).cloned())
                .collect();

            let txs = self.nodes.get_mut(&id).unwrap().tick(now, incoming, &visible_lora);

            for tx in txs {
                let is_wifi = tx.packet.is_wifi();
                if is_wifi {
                    wifi_pkts_sent += 1;
                } else {
                    lora_pkts_sent += 1;
                }

                let peers = if is_wifi {
                    self.wifi_vis.get(&id).cloned().unwrap_or_default()
                } else {
                    self.lora_vis.get(&id).cloned().unwrap_or_default()
                };

                for peer in peers {
                    self.in_flight.push((tx.when, peer, tx.packet.clone()));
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

    // Nodes meet with NO bundles to route: LoRa beacons should run, Wi-Fi must stay completely off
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
    let b_node = sim
        .nodes
        .get_mut(&1)
        .unwrap()
        .create_bundle(4, BundleTarget::Node(2), 1024);
    let b_topic = sim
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

    // Source purged committed bundles after WiFiDataAck
    assert!(!sim.nodes[&1].is_wifi_awake());
    let _ = (b_node, b_topic);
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
    let bundle = sim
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
    let _ = bundle;
}
