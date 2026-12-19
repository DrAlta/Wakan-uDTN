use std::collections::{HashMap, HashSet};

use super::*;
use crate::{
    wakan::modules::prophet::{
        prophet::{
            forwarding::{should_forward, sort_candidates},
            get_pred,
            queue::evict_one,
        },
        ForwardingStrategy, QueuePolicy,
    },
    wakan_sim::{NodeId, Time},
};

/// Helper to route transmitted packets between simulated nodes at their scheduled `tx_time`.
fn run_network_tick(
    now: Time,
    nodes: &mut HashMap<NodeId, Prophet>,
    visibility: &HashMap<NodeId, HashSet<NodeId>>,
    in_flight: &mut Vec<(Time, NodeId, ProphetPacket)>,
) {
    // Deliver packets scheduled for `now`
    let mut ready: HashMap<NodeId, Vec<ProphetPacket>> = HashMap::new();
    in_flight.retain(|(deliver_at, dst, pkt)| {
        if *deliver_at <= now {
            ready.entry(dst.clone()).or_default().push(pkt.clone());
            false
        } else {
            true
        }
    });

    let ids: Vec<NodeId> = nodes.keys().cloned().collect();
    for nid in ids {
        let incoming = ready.remove(&nid).unwrap_or_default();
        let visible = visibility.get(&nid).cloned().unwrap_or_default();
        let txs = nodes.get_mut(&nid).unwrap().tick(now, incoming, &visible);

        for tx in txs {
            for peer in &visible {
                in_flight.push((tx.when, peer.clone(), tx.packet.clone()));
            }
        }
    }
}

#[test]
fn test_three_way_hello_handshake_and_single_encounter_update() {
    let a_id = NodeId::from(1_u32);
    let b_id = NodeId::from(2_u32);

    let cfg = ProphetConfig {
        hello_interval: 5,
        link_timeout: 20,
        penc_max: 0.5,
        gamma: 1.0, // Isolate handshake encounter update from time decay
        ..Default::default()
    };

    let mut nodes = HashMap::new();
    nodes.insert(
        a_id.clone(),
        Prophet::new_with_config(a_id.clone(), cfg.clone()),
    );
    nodes.insert(b_id.clone(), Prophet::new_with_config(b_id.clone(), cfg));

    let mut vis = HashMap::new();
    vis.insert(a_id.clone(), HashSet::from([b_id.clone()]));
    vis.insert(b_id.clone(), HashSet::from([a_id.clone()]));

    let mut in_flight = Vec::new();

    // Run enough ticks for SYN -> SYNACK -> ACK handshake + keepalives
    for t in 0..15 {
        run_network_tick(t, &mut nodes, &vis, &mut in_flight);
    }

    let node_a = &nodes[&a_id];
    let node_b = &nodes[&b_id];

    assert_eq!(node_a.neighbors[&b_id].phase, NeighborPhase::Established);
    assert_eq!(node_b.neighbors[&a_id].phase, NeighborPhase::Established);

    // Encounter must only be recorded once per link establishment (not on keepalive ACKs)
    let p_ab = get_pred(&node_a.preds, &a_id, &b_id);
    assert!(
        (p_ab - 0.5).abs() < 1e-6,
        "expected P(a,b) == 0.5, got {p_ab}"
    );
}

#[test]
fn test_link_timeout_resets_neighbor_state() {
    let a_id = NodeId::from(1_u32);
    let b_id = NodeId::from(2_u32);

    let cfg = ProphetConfig {
        hello_interval: 5,
        link_timeout: 15,
        ..Default::default()
    };

    let mut node_a = Prophet::new_with_config(a_id.clone(), cfg);
    let vis_connected = HashSet::from([b_id.clone()]);
    let vis_empty = HashSet::new();

    // Tick 0: A sends SYN
    node_a.tick(0, vec![], &vis_connected);
    assert_eq!(node_a.neighbors[&b_id].phase, NeighborPhase::SynSent);

    // Tick 1: B responds SYNACK -> A enters Established
    node_a.tick(
        1,
        vec![ProphetPacket::Hello {
            from: b_id.clone(),
            version: 2,
            flag: HelloFlag::SynAck,
            timer: 5,
        }],
        &vis_connected,
    );
    assert_eq!(node_a.neighbors[&b_id].phase, NeighborPhase::Established);

    // Advance past link_timeout (1 + 16 > 15) with no contact from B
    node_a.tick(17, vec![], &vis_empty);
    assert_eq!(node_a.neighbors[&b_id].phase, NeighborPhase::Down);
    assert!(!node_a.neighbors[&b_id].encounter_recorded);
}

#[test]
fn test_aging_and_p_min_pruning() {
    let a_id = NodeId::from(1_u32);
    let b_id = NodeId::from(2_u32);

    let cfg = ProphetConfig {
        seconds_in_time_unit: 1.0,
        gamma: 0.5, // Fast decay for testing
        p_min: 0.05,
        penc_max: 0.4,
        ..Default::default()
    };

    let mut node_a = Prophet::new_with_config(a_id.clone(), cfg);
    node_a.record_encounter_if_needed(0, &b_id);
    assert!((get_pred(&node_a.preds, &a_id, &b_id) - 0.4).abs() < 1e-6);

    // After 2 time units: 0.4 * 0.5^2 = 0.10 (>= 0.05, retained)
    node_a.age_and_prune(2);
    assert!((get_pred(&node_a.preds, &a_id, &b_id) - 0.10).abs() < 1e-6);

    // After 4 time units: 0.4 * 0.5^4 = 0.025 (< 0.05, pruned)
    node_a.age_and_prune(4);
    assert!(!node_a.preds.contains_key(&b_id));
    assert_eq!(get_pred(&node_a.preds, &a_id, &b_id), 0.0);
}

#[test]
fn test_transitive_multihop_bundle_delivery() {
    let a_id = NodeId::from(1_u32);
    let b_id = NodeId::from(2_u32);
    let c_id = NodeId::from(3_u32);

    let cfg = ProphetConfig {
        hello_interval: 2,
        rib_interval: 3,
        link_timeout: 20,
        ..Default::default()
    };

    let mut nodes = HashMap::new();
    nodes.insert(
        a_id.clone(),
        Prophet::new_with_config(a_id.clone(), cfg.clone()),
    );
    nodes.insert(
        b_id.clone(),
        Prophet::new_with_config(b_id.clone(), cfg.clone()),
    );
    nodes.insert(c_id.clone(), Prophet::new_with_config(c_id.clone(), cfg));

    let mut in_flight = Vec::new();

    // Phase 1 (t = 0..10): B and C meet so B learns a route to C
    let mut vis_bc = HashMap::new();
    vis_bc.insert(b_id.clone(), HashSet::from([c_id.clone()]));
    vis_bc.insert(c_id.clone(), HashSet::from([b_id.clone()]));

    for t in 0..10 {
        run_network_tick(t, &mut nodes, &vis_bc, &mut in_flight);
    }
    assert!(get_pred(&nodes[&b_id].preds, &b_id, &c_id) > 0.0);

    // Node A creates a bundle destined for C
    let bundle = nodes
        .get_mut(&a_id)
        .unwrap()
        .create_bundle(10, c_id.clone(), 512);

    // Phase 2 (t = 10..25): A and B meet; B's RIB advertises P(b,c) > P(a,c), so A forwards to B
    let mut vis_ab = HashMap::new();
    vis_ab.insert(a_id.clone(), HashSet::from([b_id.clone()]));
    vis_ab.insert(b_id.clone(), HashSet::from([a_id.clone()]));

    for t in 10..25 {
        run_network_tick(t, &mut nodes, &vis_ab, &mut in_flight);
    }
    assert!(
        nodes[&b_id].bundles.contains_key(&bundle.id),
        "Node B should have received the bundle from A"
    );

    // Phase 3 (t = 25..40): B and C meet again; B delivers directly to C
    for t in 25..40 {
        run_network_tick(t, &mut nodes, &vis_bc, &mut in_flight);
    }
    assert!(
        nodes[&c_id].delivered.contains(&bundle.id),
        "Node C should have marked the bundle as delivered"
    );
}

#[test]
fn test_forwarding_strategies_and_sorting() {
    let dst = NodeId::from(99_u32);
    let mut b1 = Bundle {
        id: BundleId(1),
        src: NodeId::from(1_u32),
        dst: dst.clone(),
        created_at: 10,
        ttl: 100,
        size_bytes: 100,
        forward_count: 3,
        p_max: 0.6,
        fp: 0.0,
    };
    let b2 = Bundle {
        id: BundleId(2),
        src: NodeId::from(1_u32),
        dst: dst.clone(),
        created_at: 20,
        ttl: 100,
        size_bytes: 100,
        forward_count: 1,
        p_max: 0.3,
        fp: 0.0,
    };

    // GTMX blocks b1 when nf_max == 3, allows b2
    assert!(!should_forward(
        ForwardingStrategy::Gtmx,
        &b1,
        0.2,
        0.5,
        false,
        3,
        0.4
    ));
    assert!(should_forward(
        ForwardingStrategy::Gtmx,
        &b2,
        0.2,
        0.5,
        false,
        3,
        0.4
    ));

    // GTHR requires peer_p > p_thresh
    assert!(!should_forward(
        ForwardingStrategy::Gthr,
        &b2,
        0.2,
        0.35,
        false,
        5,
        0.4
    ));
    assert!(should_forward(
        ForwardingStrategy::Gthr,
        &b2,
        0.2,
        0.45,
        false,
        5,
        0.4
    ));

    // GRTR+ requires peer_p > bundle.p_max
    assert!(!should_forward(
        ForwardingStrategy::GrtrPlus,
        &b1,
        0.2,
        0.55,
        false,
        5,
        0.0
    ));
    assert!(should_forward(
        ForwardingStrategy::GrtrPlus,
        &b1,
        0.2,
        0.65,
        false,
        5,
        0.0
    ));

    // GRTRSort orders descending by (peer_p - my_p)
    b1.created_at = 5;
    let mut candidates = vec![
        (&b1, 0.4, 0.5), // diff = 0.1
        (&b2, 0.1, 0.6), // diff = 0.5
    ];
    sort_candidates(ForwardingStrategy::GrtrSort, &mut candidates);
    assert_eq!(candidates[0].0.id, BundleId(2));
}

#[test]
fn test_queue_eviction_policies() {
    let a_id = NodeId::from(1_u32);
    let d1 = NodeId::from(10_u32);
    let d2 = NodeId::from(20_u32);

    let mut preds = HashMap::new();
    preds.insert(d1.clone(), 0.2); // lower predictability -> evicted by LEPR
    preds.insert(d2.clone(), 0.8);

    let make_bundles = || {
        let mut map = HashMap::new();
        map.insert(
            BundleId(1),
            Bundle {
                id: BundleId(1),
                src: a_id.clone(),
                dst: d1.clone(),
                created_at: 10, // oldest -> evicted by FIFO
                ttl: 100,       // expires at 110
                size_bytes: 64,
                forward_count: 1,
                p_max: 0.2,
                fp: 0.5,
            },
        );
        map.insert(
            BundleId(2),
            Bundle {
                id: BundleId(2),
                src: a_id.clone(),
                dst: d2.clone(),
                created_at: 20,
                ttl: 30, // expires at 50 -> shortest lifetime -> evicted by SHLI
                size_bytes: 64,
                forward_count: 5, // highest forwards -> evicted by MOFO
                p_max: 0.8,
                fp: 2.4, // highest favorability -> evicted by MOPR
            },
        );
        map
    };
    assert_eq!(
        evict_one(&mut make_bundles(), &preds, &a_id, 25, QueuePolicy::Fifo),
        Some(BundleId(1))
    );
    assert_eq!(
        evict_one(&mut make_bundles(), &preds, &a_id, 25, QueuePolicy::Mofo),
        Some(BundleId(2))
    );
    assert_eq!(
        evict_one(&mut make_bundles(), &preds, &a_id, 25, QueuePolicy::Mopr),
        Some(BundleId(2))
    );
    assert_eq!(
        evict_one(&mut make_bundles(), &preds, &a_id, 25, QueuePolicy::Shli),
        Some(BundleId(2))
    );
    assert_eq!(
        evict_one(&mut make_bundles(), &preds, &a_id, 25, QueuePolicy::Lepr),
        Some(BundleId(1))
    );
}
