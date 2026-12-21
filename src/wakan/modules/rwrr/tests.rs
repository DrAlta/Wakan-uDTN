//! Unit and integration tests for Rendezvous with Rama Routing (`RwRR`).

use crate::wakan::modules::frac_min_hash::{FracMinHashId, PrecisionTier, TruncatedFmhId};

use super::*;

#[test]
fn test_conflu_session_peer_leave_vs_self_departure() {
    let self_id = 100;
    // Use 0.50 departure threshold: leaving behind >50% of the Conflu triggers SelfDeparted
    let mut session = ConfluSession::new(self_id, 3, 0.50);

    // Build a 5-node meeting spot {100, 1, 2, 3, 4}
    session.peer_join(0, 1);
    session.peer_join(1, 2);
    session.peer_join(2, 3);
    session.peer_join(3, 4);

    // Let the initial wave settle (avg delta = 1 -> settles at t = 6)
    assert_eq!(session.tick(6), SettleOutcome::MergedIntoCurrent);

    // 1. One peer leaves -> 4/5 (80%) of the gathering remains -> PeerDeparted
    assert_eq!(session.peer_leave(4), LeaveOutcome::PeerDeparted);

    // 2. Local node walks away with co-traveler 5, leaving original cluster {1, 2, 3} behind
    session.peer_join(7, 5);
    assert_eq!(session.peer_leave(1), LeaveOutcome::PeerDeparted);

    // When peer 2 leaves, only {100, 3} remain out of the original 5-node Conflu {100, 1, 2, 3, 4}
    // (2/5 = 40% < 50% threshold) -> triggers SelfDeparted!
    match session.peer_leave(2) {
        LeaveOutcome::SelfDeparted(finalized_conflu) => {
            assert_eq!(finalized_conflu.contains_node(1), Some(true));
            assert_eq!(finalized_conflu.contains_node(4), Some(true));
        }
        other => panic!("expected SelfDeparted when leaving original cluster, got {other:?}"),
    }

    // New session retains remaining established peer {3} while newbie {5} settles
    assert_eq!(session.current_peer_count(), 1);
    assert_eq!(
        session.peer_leave(3),
        LeaveOutcome::SelfDeparted(FracMinHashId::from_nodes([100, 3]).unwrap())
    );
    // Now only co-traveler 5 remains in the new session
    assert_eq!(session.current_peer_count(), 1);
}

#[test]
fn test_conflu_session_traveling_party_enters_new_gathering() {
    let mut session = ConfluSession::new(1, 3, 0.30);

    // Traveling party {1, 10, 11}
    session.peer_join(0, 10);
    session.peer_join(1, 11);
    assert_eq!(session.tick(6), SettleOutcome::MergedIntoCurrent);

    // Walk into a distinct gathering {20, 21, 22, 23, 24}
    for (offset, peer) in (20..=24).enumerate() {
        session.peer_join(10 + offset as u64, peer);
    }

    match session.tick(20) {
        SettleOutcome::EnteredNewConflu(transit_id) => {
            assert_eq!(transit_id.contains_node(10), Some(true));
            assert_eq!(transit_id.contains_node(11), Some(true));
            assert_eq!(transit_id.contains_node(20), Some(false));
        }
        other => panic!("expected EnteredNewConflu on arriving at new crowd, got {other:?}"),
    }
}

#[test]
fn test_belief_propagation_diamond_and_parent_damping() {
    let c_root = FracMinHashId::from_nodes([1, 2, 3]).unwrap();
    let c_mid1 = FracMinHashId::from_nodes([4, 5, 6]).unwrap();
    let c_mid2 = FracMinHashId::from_nodes([7, 8, 9]).unwrap();
    let c_dst = FracMinHashId::from_nodes([10, 11, 12]).unwrap();

    let mut graph = ConfluGraph::new(0.75, 64);
    // Primary SPT path: root -> mid1 -> dst (0.8 * 0.5 = 0.40)
    graph.record_transition(&c_root, &c_mid1, 0.8);
    graph.record_transition(&c_mid1, &c_dst, 0.5);
    // Secondary non-SPT path: root -> mid2 -> dst (0.6 * 0.5 = 0.30)
    graph.record_transition(&c_root, &c_mid2, 0.6);
    graph.record_transition(&c_mid2, &c_dst, 0.5);
    // Reverse edge from mid1 -> root (must not inflate root above 1.0)
    graph.record_transition(&c_mid1, &c_root, 0.9);

    let root_key = graph.resolve_or_insert_key(&c_root);
    let dst_key = graph.resolve_or_insert_key(&c_dst);

    let cfg = RwrrConfig {
        non_spt_penalty: 0.5,
        bp_iterations: 2,
        ..Default::default()
    };

    let reach = graph.compute_reachability_from(root_key, &cfg);
    assert_eq!(reach[&root_key], 1.0);

    // SPT gives 0.40; secondary path adds 0.30 * 0.5 = 0.15 via Noisy-OR -> 1 - 0.60 * 0.85 = 0.49
    let dst_prob = reach[&dst_key];
    assert!(
        (dst_prob - 0.49).abs() < 1e-6,
        "expected diamond reachability ~0.49, got {dst_prob}"
    );
}

#[test]
fn test_backward_pheromone_ingestion_with_truncated_hops() {
    let c0 = FracMinHashId::from_nodes([10, 11, 12, 13]).unwrap();
    let c1 = FracMinHashId::from_nodes([20, 21, 22, 23]).unwrap();
    let c2 = FracMinHashId::from_nodes([30, 31, 32, 33]).unwrap();

    let trail = PheromoneTrail::new(vec![
        PheromoneHop {
            conflu: TruncatedFmhId::from_sketch(&c0, PrecisionTier::Bits64),
            likelihood: 0.6,
        },
        PheromoneHop {
            conflu: TruncatedFmhId::from_sketch(&c1, PrecisionTier::Bits64),
            likelihood: 0.7,
        },
        PheromoneHop {
            conflu: TruncatedFmhId::from_sketch(&c2, PrecisionTier::Bits64),
            likelihood: 0.8,
        },
    ])
    .truncate_by_hop_distance();

    let mut graph = ConfluGraph::new(0.75, 64);
    let reinforced = graph.ingest_pheromone(&c2, &trail);
    assert_eq!(reinforced, 2);
    assert!((graph.edge_weight(&c1, &c2).unwrap() - 0.8).abs() < 1e-6);
    assert!((graph.edge_weight(&c0, &c1).unwrap() - 0.7).abs() < 1e-6);
}

#[test]
fn test_conflu_capacity_table_min_eviction_and_hold_scoring() {
    let mut table = ConfluCapacityTable::new(16, 0.75);

    // Insert 16 Conflus with capacities 10 KB ..= 160 KB
    for i in 1u64..=16 {
        let sketch = FracMinHashId::from_nodes([i * 100, i * 100 + 1]).unwrap();
        let key = TruncatedFmhId::from_sketch(&sketch, PrecisionTier::Bits64);
        table.record_conflu_capacity(&key, (i as usize) * 10 * 1024);
    }

    // Insert a 17th spacious Conflu (500 KB) -> must evict the lowest entry (i = 1, 10 KB)
    let big_sketch = FracMinHashId::from_nodes([9991, 9992]).unwrap();
    let big_key = TruncatedFmhId::from_sketch(&big_sketch, PrecisionTier::Bits64);
    table.record_conflu_capacity(&big_key, 500 * 1024);

    let smallest_sketch = FracMinHashId::from_nodes([100, 101]).unwrap();
    let smallest_key = TruncatedFmhId::from_sketch(&smallest_sketch, PrecisionTier::Bits64);
    assert!(
        table.estimated_free_bytes(&smallest_key).is_none(),
        "expected lowest-capacity Conflu to be evicted when table exceeds budget"
    );
    assert_eq!(
        table.estimated_free_bytes(&big_key),
        Some((500 * 1024) as f64)
    );

    // A 20 KB Conflu (i = 2) cannot hold a 50 KB bundle (score == 0.0), while big_key gets ~1.0
    let tight_sketch = FracMinHashId::from_nodes([200, 201]).unwrap();
    let tight_key = TruncatedFmhId::from_sketch(&tight_sketch, PrecisionTier::Bits64);
    assert_eq!(table.handoff_and_hold_prob(&tight_key, 50 * 1024), 0.0);
    assert!(table.handoff_and_hold_prob(&big_key, 50 * 1024) > 0.95);
}
use std::collections::{HashMap, HashSet};

use crate::wakan_sim::{NodeId, Time};

/// Dual-radio network test harness simulating separate LoRa (control) and Wi-Fi
/// (`Rama Incident` / mule) visibility graphs and packet delivery times.
struct DualRadioSim {
    nodes: HashMap<u64, RwrrRouter>,
    node_ids: HashMap<u64, NodeId>,
    lora_vis: HashMap<u64, HashSet<u64>>,
    wifi_vis: HashMap<u64, HashSet<u64>>,
    ctrl_in_flight: Vec<(Time, u64, RwrrControlPacket)>,
    mule_in_flight: Vec<(Time, u64, RwrrMulePacket)>,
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

    fn add_node(&mut self, id_u64: u64, cfg: RwrrConfig) {
        let nid = NodeId::from(id_u64 as u32);
        self.node_ids.insert(id_u64, nid.clone());
        self.nodes.insert(id_u64, RwrrRouter::new(nid, id_u64, cfg));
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

        let mut ready_ctrl: HashMap<u64, Vec<RwrrControlPacket>> = HashMap::new();
        self.ctrl_in_flight.retain(|(deliver_at, dst, pkt)| {
            if *deliver_at <= now {
                ready_ctrl.entry(*dst).or_default().push(pkt.clone());
                false
            } else {
                true
            }
        });

        let mut ready_mule: HashMap<u64, Vec<RwrrMulePacket>> = HashMap::new();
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
    let cfg = RwrrConfig {
        heartbeat_interval: 3,
        ..Default::default()
    };

    sim.add_node(1, cfg.clone());
    sim.add_node(2, cfg);
    sim.connect_lora(1, 2);
    sim.connect_wifi(1, 2);

    let mut total_lora = 0;
    let mut total_wifi = 0;

    // Nodes meet with NO bundles to route: Heartbeats & one-time ConfluGreetings run,
    // while Wi-Fi stays completely asleep
    for t in 0..15 {
        let (lora, wifi) = sim.step(t);
        total_lora += lora;
        total_wifi += wifi;
        assert!(!sim.nodes[&1].is_wifi_awake());
        assert!(!sim.nodes[&2].is_wifi_awake());
    }

    assert!(total_lora > 0, "expected LoRa heartbeats and greetings");
    assert_eq!(total_wifi, 0, "expected zero Wi-Fi packets when idle");
}

#[test]
fn test_forged_wifi_direct_bundolphin_delivery() {
    let mut sim = DualRadioSim::new();
    let cfg = RwrrConfig {
        heartbeat_interval: 2,
        bundolphin_max_bytes: 512,
        ..Default::default()
    };

    sim.add_node(1, cfg.clone());
    sim.add_node(2, cfg);

    sim.connect_lora(1, 2);
    sim.connect_wifi(1, 2);

    // Initial heartbeats and greetings discover neighbor
    for t in 0..4 {
        sim.step(t);
    }

    // Node 1 creates a 1536-byte bundle (3 Bundolphins of 512B each) for Node 2
    let (bundle_id, units) = sim.nodes.get_mut(&1).unwrap().create_bundle(4, 2, 1536);
    assert_eq!(units.len(), 3);

    let mut wifi_frames = 0;
    for t in 4..16 {
        let (_, wifi) = sim.step(t);
        wifi_frames += wifi;
    }

    // Expect PodManifest + 3 BundolphinData pearls + PodDespawnAck (>= 5 Wi-Fi frames)
    assert!(wifi_frames >= 5, "expected Spaghettification pod frames");
    assert!(sim.nodes[&2].is_delivered(bundle_id));
    assert_eq!(sim.nodes[&1].used_buffer_bytes(), 0);
    assert!(!sim.nodes[&1].is_wifi_awake());
    assert!(!sim.nodes[&2].is_wifi_awake());
}

#[test]
fn test_multihop_trajectory_auction_and_delivery_receipt_despawn() {
    let mut sim = DualRadioSim::new();
    let cfg = RwrrConfig {
        min_cycle_visits: 1,
        heartbeat_interval: 2,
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

    // Phase 2 (t = 16..30): Source (1) creates a bundle for Node 3 and meets Mule (2)
    let (bundle_id, _) = sim.nodes.get_mut(&1).unwrap().create_bundle(16, 3, 2048);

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

    assert!(sim.nodes[&3].is_delivered(bundle_id));
    assert_eq!(sim.nodes[&1].used_buffer_bytes(), 0);
    assert_eq!(sim.nodes[&2].used_buffer_bytes(), 0);
    assert!(!sim.nodes[&1].is_wifi_awake());
    assert!(!sim.nodes[&2].is_wifi_awake());
    assert!(!sim.nodes[&3].is_wifi_awake());
}
#[test]
fn test_rama_converge_coalition_bundolphin_slicing() {
    let mut sim = DualRadioSim::new();

    // Source (1) has plenty of buffer; Mules (2, 3) each have room for only 2 Bundolphins (2 KB);
    // Destination (4) has full buffer.
    let src_cfg = RwrrConfig {
        min_cycle_visits: 1,
        heartbeat_interval: 2,
        link_timeout: 5,
        bundolphin_max_bytes: 1024,
        max_buffer_bytes: 16 * 1024,
        forge_threshold: 0.01,
        ..Default::default()
    };
    let mule_cfg = RwrrConfig {
        max_buffer_bytes: 2048, // Fits strictly 2 of the 4 Bundolphins
        ..src_cfg.clone()
    };

    sim.add_node(1, src_cfg.clone());
    sim.add_node(2, mule_cfg.clone());
    sim.add_node(3, mule_cfg);
    sim.add_node(4, src_cfg);

    // Phase 1: Both Mule 2 and Mule 3 visit Destination 4 in the same Conflu {2, 3, 4}
    sim.connect_lora(2, 4);
    sim.connect_lora(3, 4);
    sim.connect_lora(2, 3);
    for t in 0..8 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 4);
    sim.disconnect_lora(3, 4);
    sim.disconnect_lora(2, 3);
    for t in 8..16 {
        sim.step(t);
    }

    // Phase 2: Source 1 creates a 4096-byte bundle (4 Bundolphins of 1024B) and meets Mules 2 & 3.
    // Neither mule can hold all 4 Bundolphins alone -> Rama Converge coalition splits 2 + 2!
    let (bundle_id, units) = sim.nodes.get_mut(&1).unwrap().create_bundle(16, 4, 4096);
    assert_eq!(units.len(), 4);

    sim.connect_lora(1, 2);
    sim.connect_lora(1, 3);
    sim.connect_lora(2, 3);
    sim.connect_wifi(1, 2);
    sim.connect_wifi(1, 3);
    for t in 16..30 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 2);
    sim.disconnect_lora(1, 3);
    sim.disconnect_lora(2, 3);
    sim.disconnect_wifi(1, 2);
    sim.disconnect_wifi(1, 3);

    // Source 1 has handed off all 4 Bundolphins; Mule 2 holds 2048B and Mule 3 holds 2048B
    assert_eq!(sim.nodes[&1].used_buffer_bytes(), 0);
    assert_eq!(sim.nodes[&2].used_buffer_bytes(), 2048);
    assert_eq!(sim.nodes[&3].used_buffer_bytes(), 2048);

    // Phase 3: Mules 2 and 3 arrive at Destination 4 separately and reassemble the full bundle
    sim.connect_lora(2, 4);
    sim.connect_wifi(2, 4);
    for t in 30..40 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 4);
    sim.disconnect_wifi(2, 4);

    // Only 2 of 4 Bundolphins arrived so far -> not yet delivered
    assert!(!sim.nodes[&4].is_delivered(bundle_id));

    sim.connect_lora(3, 4);
    sim.connect_wifi(3, 4);
    for t in 40..50 {
        sim.step(t);
    }

    assert!(
        sim.nodes[&4].is_delivered(bundle_id),
        "expected Destination 4 to reassemble bundle from both coalition mules"
    );
    assert_eq!(sim.nodes[&2].used_buffer_bytes(), 0);
    assert_eq!(sim.nodes[&3].used_buffer_bytes(), 0);
}

#[test]
fn test_spaghettification_partial_drop_and_recovery() {
    let mut sim = DualRadioSim::new();
    let cfg = RwrrConfig {
        heartbeat_interval: 2,
        link_timeout: 4,
        bundolphin_max_bytes: 512,
        ..Default::default()
    };

    sim.add_node(1, cfg.clone());
    sim.add_node(2, cfg);

    // Discover neighbor over LoRa
    sim.connect_lora(1, 2);
    for t in 0..4 {
        sim.step(t);
    }

    // Node 1 creates a 2048-byte bundle (4 Bundolphins of 512B) for Node 2
    let (bundle_id, _) = sim.nodes.get_mut(&1).unwrap().create_bundle(4, 2, 2048);

    // Run control handshake (ForgeRendezvous -> ForgeAck), then connect Wi-Fi for just 1 tick
    // and abruptly drop Wi-Fi before PodDespawnAck returns to Node 1!
    for t in 4..7 {
        sim.step(t);
    }
    sim.connect_wifi(1, 2);
    sim.step(7); // Node 1 transmits PodManifest + 4 BundolphinData pearls (arrive at t = 8)
    sim.step(8); // Node 2 receives pearls and queues PodDespawnAck (arrive at t = 9)
    sim.disconnect_wifi(1, 2);

    // Let PodDespawnAck arrive (or if Wi-Fi dropped before ack, verify partial state consistency)
    sim.step(9);

    // Reconnect Wi-Fi and finish any remaining transfer
    sim.connect_wifi(1, 2);
    for t in 10..20 {
        sim.step(t);
    }

    assert!(sim.nodes[&2].is_delivered(bundle_id));
    assert_eq!(sim.nodes[&1].used_buffer_bytes(), 0);
    assert!(!sim.nodes[&1].is_wifi_awake());
    assert!(!sim.nodes[&2].is_wifi_awake());
}

#[test]
fn test_trajectory_auction_chooses_conflu_b_over_conflu_a() {
    let mut sim = DualRadioSim::new();
    let cfg = RwrrConfig {
        min_cycle_visits: 1,
        heartbeat_interval: 2,
        link_timeout: 4,
        forge_threshold: 0.01,
        rendezvous_ttl: 30,
        ..Default::default()
    };

    // Node 1: Carrier visiting Conflu A ({1, 10}) -> Conflu B ({1, 3, 20})
    // Node 3: Relay mule traveling Conflu B ({1, 3, 20}) -> Conflu X ({3, 99})
    // Nodes 10, 20: Conflu anchor peers; Node 99: Destination
    for id in [1, 3, 10, 20, 99] {
        sim.add_node(id, cfg.clone());
    }

    // 1. Train Node 1's cycle: Conflu A = {1, 10}, Conflu B = {1, 3, 20}
    sim.connect_lora(1, 10);
    for t in 0..5 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 10);
    for t in 5..10 {
        sim.step(t);
    }

    sim.connect_lora(1, 3);
    sim.connect_lora(1, 20);
    sim.connect_lora(3, 20);
    for t in 10..15 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 3);
    sim.disconnect_lora(1, 20);
    sim.disconnect_lora(3, 20);
    for t in 15..20 {
        sim.step(t);
    }

    // 2. Train Node 3's path from Conflu B -> Conflu X ({3, 99})
    sim.connect_lora(3, 99);
    for t in 20..26 {
        sim.step(t);
    }
    sim.disconnect_lora(3, 99);
    for t in 26..31 {
        sim.step(t);
    }

    // 3. Node 1 arrives at Conflu A ({1, 10}) with a bundle for Node 99 while Node 3 is
    //    reachable over long-range LoRa (but NOT yet in Wi-Fi range).
    let (bundle_id, _) = sim.nodes.get_mut(&1).unwrap().create_bundle(31, 99, 2048);

    sim.connect_lora(1, 10);
    sim.connect_lora(1, 3);
    for t in 31..36 {
        sim.step(t);
    }

    // Because the agreed handoff is Conflu B, Wi-Fi stays ASLEEP while at Conflu A!
    assert!(
        !sim.nodes[&1].is_wifi_awake(),
        "Wi-Fi must stay asleep at Conflu A while waiting to reach Conflu B"
    );

    // 4. Node 1 leaves Conflu A and enters Conflu B ({1, 3, 20}) where Wi-Fi is in range
    sim.disconnect_lora(1, 10);
    for t in 36..41 {
        sim.step(t);
    }
    sim.connect_lora(1, 20);
    sim.connect_lora(3, 20);
    sim.connect_wifi(1, 3);

    let mut wifi_frames = 0;
    for t in 41..52 {
        let (_, wifi) = sim.step(t);
        wifi_frames += wifi;
    }

    assert!(wifi_frames >= 3, "expected Wi-Fi pod transfer at Conflu B");
    assert_eq!(sim.nodes[&1].used_buffer_bytes(), 0);
    assert_eq!(sim.nodes[&3].used_buffer_bytes(), 2048);
    assert!(!sim.nodes[&1].is_wifi_awake());
    assert!(!sim.nodes[&3].is_wifi_awake());
    let _ = bundle_id;
}

#[test]
fn test_rama_depot_load_shedding_across_conflu() {
    let mut sim = DualRadioSim::new();
    let cfg = RwrrConfig {
        heartbeat_interval: 2,
        link_timeout: 5,
        max_buffer_bytes: 10 * 1024,
        depot_offload_ratio: 0.70, // Trigger Rama Depot offload above 7 KB
        forge_threshold: 0.01,
        ..Default::default()
    };

    // Node 1 (Congested holder), Node 2 (Lightly loaded peer in same Rama Drove), Node 99 (Dest)
    sim.add_node(1, cfg.clone());
    sim.add_node(2, cfg.clone());
    sim.add_node(99, cfg);

    // Both Node 1 and Node 2 visit Destination 99 equally so their topological scores match
    sim.connect_lora(1, 99);
    sim.connect_lora(2, 99);
    for t in 0..6 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 99);
    sim.disconnect_lora(2, 99);
    for t in 6..12 {
        sim.step(t);
    }

    // Fill Node 1's buffer to 80% (8 KB out of 10 KB) with two bundles for Node 99
    let (b1, _) = sim.nodes.get_mut(&1).unwrap().create_bundle(12, 99, 4096);
    let (b2, _) = sim.nodes.get_mut(&1).unwrap().create_bundle(12, 99, 4096);
    assert_eq!(sim.nodes[&1].used_buffer_bytes(), 8192);

    // Node 1 and Node 2 meet in a Rama Drove: because Node 1 is >70% full, it enters Rama Depot
    // load-shedding mode and offloads custody to lightly loaded Node 2!
    sim.connect_lora(1, 2);
    sim.connect_wifi(1, 2);
    for t in 12..25 {
        sim.step(t);
    }

    assert!(
        sim.nodes[&2].used_buffer_bytes() >= 4096,
        "expected lightly loaded peer Node 2 to absorb custody via Rama Depot load-shedding"
    );
    let _ = (b1, b2);
}

#[test]
fn test_cul_de_sac_spur_backtracking_via_leg_memory() {
    let mut sim = DualRadioSim::new();
    let cfg = RwrrConfig {
        min_cycle_visits: 2,
        heartbeat_interval: 2,
        link_timeout: 4,
        forge_threshold: 0.01,
        rendezvous_ttl: 30,
        leg_memory_ttl: 60,
        ..Default::default()
    };

    // Topology:
    //   Conflu D ({4, 99}) <---[Mule 4]--- Conflu A ({1, 2, 4, 10, 11}) ---[Mule 2]---> Conflu B ({2, 20}) [Dead End]
    //   Transient node 21 seeds Mule 2 with a stale belief about Conflu B -> 99, then leaves.
    for id in [1, 2, 4, 10, 11, 20, 21, 99] {
        sim.add_node(id, cfg.clone());
    }

    // 1. Train Mule 2's repeatable cycle (2 visits each to {2, 10} and {2, 20}):
    //    Visit 1: {2, 10} -> {2, 20}
    sim.connect_lora(2, 10);
    for t in 0..5 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 10);
    for t in 5..9 {
        sim.step(t);
    }

    sim.connect_lora(2, 20);
    for t in 9..14 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 20);
    for t in 14..18 {
        sim.step(t);
    }

    //    Visit 2: {2, 10} -> {2, 20} (reaches min_cycle_visits = 2 for Mule 2)
    sim.connect_lora(2, 10);
    for t in 18..23 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 10);
    for t in 23..27 {
        sim.step(t);
    }

    sim.connect_lora(2, 20);
    for t in 27..32 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 20);
    for t in 32..36 {
        sim.step(t);
    }

    // Seed Mule 2 with a stale belief via transient node 21 that Conflu B ({2, 20}) reaches 99,
    // while Node 20 itself has NO active route to 99 in Phase 4
    sim.connect_lora(21, 99);
    for t in 36..41 {
        sim.step(t);
    }
    sim.disconnect_lora(21, 99);
    for t in 41..45 {
        sim.step(t);
    }
    sim.connect_lora(20, 21);
    for t in 45..50 {
        sim.step(t);
    }
    sim.disconnect_lora(20, 21);
    for t in 50..54 {
        sim.step(t);
    }
    sim.connect_lora(2, 20);
    sim.connect_lora(20, 21);
    sim.connect_lora(2, 21);
    for t in 54..59 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 20);
    sim.disconnect_lora(20, 21);
    sim.disconnect_lora(2, 21);
    for t in 59..63 {
        sim.step(t);
    }

    // 2. Train Mule 4's repeatable live route (2 visits each to {4, 11} and {4, 99}):
    //    Visit 1: {4, 11} -> {4, 99}
    sim.connect_lora(4, 11);
    for t in 63..68 {
        sim.step(t);
    }
    sim.disconnect_lora(4, 11);
    for t in 68..72 {
        sim.step(t);
    }
    sim.connect_lora(4, 99);
    for t in 72..77 {
        sim.step(t);
    }
    sim.disconnect_lora(4, 99);
    for t in 77..81 {
        sim.step(t);
    }

    //    Visit 2: {4, 11} -> {4, 99} (reaches min_cycle_visits = 2 for Mule 4)
    sim.connect_lora(4, 11);
    for t in 81..86 {
        sim.step(t);
    }
    sim.disconnect_lora(4, 11);
    for t in 86..90 {
        sim.step(t);
    }
    sim.connect_lora(4, 99);
    for t in 90..95 {
        sim.step(t);
    }
    sim.disconnect_lora(4, 99);
    for t in 95..99 {
        sim.step(t);
    }
    // 3. Source 1 meets Mule 2 on its outbound leg toward Conflu B and hands off bundle for Node 99
    let (bundle_id, _) = sim.nodes.get_mut(&1).unwrap().create_bundle(99, 99, 2048);

    sim.connect_lora(1, 2);
    sim.connect_wifi(1, 2);
    for t in 99..110 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 2);
    sim.disconnect_wifi(1, 2);
    for t in 110..115 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 10);
    sim.disconnect_lora(2, 10);
    for t in 110..115 {
        sim.step(t);
    }

    // 4. Mule 2 visits dead-end Conflu B ({2, 20}) — nobody can deliver to 99, so Mule 2 keeps it
    sim.connect_lora(2, 20);
    sim.connect_wifi(2, 20);
    for t in 115..123 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 20);
    sim.disconnect_wifi(2, 20);
    for t in 123..128 {
        sim.step(t);
    }

    // 5. Mule 2 backtracks to Conflu A ({2, 4, 10, 11}) and hands off to Mule 4 (Conflu D -> 99)
    sim.connect_lora(2, 4);
    sim.connect_lora(2, 10);
    sim.connect_lora(2, 11);
    sim.connect_lora(4, 10);
    sim.connect_lora(4, 11);
    sim.connect_wifi(2, 4);
    for t in 128..140 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 4);
    sim.disconnect_lora(2, 10);
    sim.disconnect_lora(2, 11);
    sim.disconnect_lora(4, 10);
    sim.disconnect_lora(4, 11);
    sim.disconnect_wifi(2, 4);
    for t in 140..145 {
        sim.step(t);
    }

    // 6. Mule 4 delivers to Destination 99 at Conflu D
    sim.connect_lora(4, 99);
    sim.connect_wifi(4, 99);
    for t in 145..158 {
        sim.step(t);
    }

    assert!(
        sim.nodes[&99].is_delivered(bundle_id),
        "expected bundle to backtrack from dead-end Conflu B and deliver via Mule 4"
    );
    assert_eq!(sim.nodes[&1].used_buffer_bytes(), 0);
    assert_eq!(sim.nodes[&2].used_buffer_bytes(), 0);
    assert_eq!(sim.nodes[&4].used_buffer_bytes(), 0);
}

#[test]
fn test_depot_claim_stub_and_targeted_pickup() {
    let mut sim = DualRadioSim::new();
    let cfg = RwrrConfig {
        min_cycle_visits: 1,
        heartbeat_interval: 2,
        link_timeout: 4,
        forge_threshold: 0.01,
        rendezvous_ttl: 30,
        max_buffer_bytes: 512 * 1024,
        ..Default::default()
    };

    // Node 1: Origin / Rama Depot at Conflu_Depot ({1, 10})
    // Node 2: Mule traveling Conflu_Depot ({1, 2, 10}) <-> Conflu_Likely ({2, 20})
    // Node 20: Anchor peer cycling {20, 99} <-> {2, 20}
    // Node 99: Destination (initially offline while the 200 KB bundle rests at Depot 1)
    for id in [1, 2, 10, 20, 99] {
        sim.add_node(id, cfg.clone());
    }

    // 1. Train topology:
    //    - Depot 1 establishes Conflu_Depot ({1, 10})
    //    - Anchor 20 completes a real cycle {20, 99} -> {2, 20} -> {20, 99} -> {2, 20} so Mule 2
    //      learns the directed transition C_2_20 -> C_20_99
    sim.connect_lora(1, 10);
    for t in 0..5 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 10);
    for t in 5..10 {
        sim.step(t);
    }

    sim.connect_lora(20, 99);
    for t in 10..15 {
        sim.step(t);
    }
    sim.disconnect_lora(20, 99);
    for t in 15..18 {
        sim.step(t);
    }

    sim.connect_lora(2, 20);
    for t in 18..23 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 20);
    for t in 23..26 {
        sim.step(t);
    }

    sim.connect_lora(20, 99);
    for t in 26..31 {
        sim.step(t);
    }
    sim.disconnect_lora(20, 99);
    for t in 31..34 {
        sim.step(t);
    }

    sim.connect_lora(2, 20);
    for t in 34..39 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 20);

    // 2. Destination 99 is offline. Depot 1 creates a heavy 200 KB Data bundle and emits a
    //    lightweight 24-byte ClaimStub routed toward Conflu_Likely via Mule 2.
    let heavy_bytes = 200 * 1024;
    let (heavy_id, _) = sim
        .nodes
        .get_mut(&1)
        .unwrap()
        .create_bundle(39, 99, heavy_bytes);
    let stub = sim
        .nodes
        .get_mut(&1)
        .unwrap()
        .park_in_depot_and_emit_stub(39, heavy_id)
        .expect("expected ClaimStub created");
    assert_eq!(stub.size_bytes, CLAIM_STUB_BYTES);

    // Depot 1 meets Mule 2: Mule 2 carries only the 24-byte ClaimStub (NOT the 200 KB payload)
    sim.connect_lora(1, 2);
    sim.connect_lora(1, 10);
    sim.connect_lora(2, 10);
    sim.connect_wifi(1, 2);
    for t in 39..53 {
        sim.step(t);
    }
    sim.disconnect_lora(1, 2);
    sim.disconnect_lora(1, 10);
    sim.disconnect_lora(2, 10);
    sim.disconnect_wifi(1, 2);
    for t in 53..58 {
        sim.step(t);
    }

    assert_eq!(sim.nodes[&1].used_buffer_bytes(), heavy_bytes);
    assert_eq!(sim.nodes[&2].used_buffer_bytes(), CLAIM_STUB_BYTES);

    // 3. Mule 2 arrives at Conflu_Likely ({2, 20}) where Destination 99 now appears and delivers
    //    the 24-byte ClaimStub
    sim.connect_lora(2, 20);
    sim.connect_lora(2, 99);
    sim.connect_lora(20, 99);
    sim.connect_wifi(2, 99);
    for t in 58..69 {
        sim.step(t);
    }
    sim.disconnect_lora(2, 20);
    sim.disconnect_lora(2, 99);
    sim.disconnect_lora(20, 99);
    sim.disconnect_wifi(2, 99);
    for t in 69..74 {
        sim.step(t);
    }

    assert!(sim.nodes[&99].is_delivered(stub.bundle_id));

    // 4. Destination 99 sends a targeted PickupRequest to Depot 1 and pulls the 200 KB payload
    sim.connect_lora(1, 99);
    sim.connect_wifi(1, 99);
    for t in 74..90 {
        sim.step(t);
    }

    assert!(
        sim.nodes[&99].is_delivered(heavy_id),
        "expected Destination 99 to pull the 200 KB bundle directly from Depot 1"
    );
    assert_eq!(sim.nodes[&1].used_buffer_bytes(), 0);
    assert!(!sim.nodes[&1].is_wifi_awake());
    assert!(!sim.nodes[&99].is_wifi_awake());
}
