#[cfg(feature = "frac_min_hash")]
use super::*;
#[cfg(feature = "frac_min_hash")]
use crate::wakan::modules::frac_min_hash::{FracMinHashId, TruncatedFmhId};

#[cfg(feature = "frac_min_hash")]
#[test]
fn test_belief_propagation_diamond_and_parent_damping() {
    let c_root = FracMinHashId::from_nodes([1, 2, 3]).unwrap();
    let c_mid1 = FracMinHashId::from_nodes([4, 5, 6]).unwrap();
    let c_mid2 = FracMinHashId::from_nodes([7, 8, 9]).unwrap();
    let c_dst = FracMinHashId::from_nodes([10, 11, 12]).unwrap();

    let mut graph = ConfluGraph::new(0.75);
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

    let cfg = RoutingConfig {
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

#[cfg(feature = "frac_min_hash")]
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

    let mut graph = ConfluGraph::new(0.75);
    let reinforced = graph.ingest_pheromone(&c2, &trail);
    assert_eq!(reinforced, 2);
    assert!((graph.edge_weight(&c1, &c2).unwrap() - 0.8).abs() < 1e-6);
    assert!((graph.edge_weight(&c0, &c1).unwrap() - 0.7).abs() < 1e-6);
}
