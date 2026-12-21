use super::*;

#[test]
fn test_asymmetric_subset_containment_and_cardinality() {
    // Small 3-node traveling party inside a 50-node gathering
    let party = FracMinHashId::from_nodes([10, 20, 30]).expect("non-empty party");
    let crowd_nodes: Vec<u64> = (1..=50).collect();
    let crowd = FracMinHashId::from_nodes(crowd_nodes).expect("non-empty crowd");

    // Party is 100% contained in the crowd despite 16x size difference
    assert!(
        (party.containment(&crowd) - 1.0).abs() < 1e-6,
        "expected party containment ~1.0 inside crowd, got {}",
        party.containment(&crowd)
    );

    // Reverse containment |crowd ∩ party| / |crowd| should be small (~3/50 = 0.06)
    assert!(
        crowd.containment(&party) < 0.25,
        "expected reverse containment to reflect size ratio, got {}",
        crowd.containment(&party)
    );

    // Symmetric containment still recognizes the subset match
    assert!((party.symmetric_containment(&crowd) - 1.0).abs() < 1e-6);

    // Cardinality estimate of 50-node crowd should be reasonably close to 50
    let est_n = crowd.estimated_cardinality();
    assert!(
        est_n > 25.0 && est_n < 100.0,
        "expected estimated cardinality near 50, got {est_n}"
    );
}

#[test]
fn test_streaming_union_and_point_membership() {
    let obs1 = FracMinHashId::from_nodes([101, 102, 103]).unwrap();
    let obs2 = FracMinHashId::from_nodes([104, 105, 106]).unwrap();

    let mut clique = obs1.clone();
    clique.merge_union(&obs2);

    assert_eq!(clique.len(), 6);
    assert_eq!(clique.contains_node(101), Some(true));
    assert_eq!(clique.contains_node(106), Some(true));
    assert_eq!(clique.contains_node(999), Some(false));
}

#[test]
fn test_wire_truncation_and_roundtrip_all_tiers() {
    let nodes: Vec<u64> = (100..130).collect();
    let sketch = FracMinHashId::from_nodes(nodes).unwrap();

    let t64 = TruncatedFmhId::from_sketch(&sketch, PrecisionTier::Bits64);
    assert_eq!(t64.to_bytes().len(), 8);

    let t48 = t64.truncate_to(PrecisionTier::Bits48);
    assert_eq!(t48.to_bytes().len(), 6);

    let t32 = t48.truncate_to(PrecisionTier::Bits32);
    assert_eq!(t32.to_bytes().len(), 4);

    let t16 = t32.truncate_to(PrecisionTier::Bits16);
    assert_eq!(t16.to_bytes().len(), 2);

    // Verify exact byte round-trip for every precision tier
    for t in [t64, t48, t32, t16] {
        let wire = t.to_bytes();
        let decoded = TruncatedFmhId::from_bytes(&wire, t.tier).expect("valid wire bytes");
        assert_eq!(t, decoded);
    }

    // A 16-bit truncated hop from 14+ hops away must still match its full 64-bit self
    assert!(
        t16.symmetric_containment(&t64) > 0.85,
        "expected truncated 16-bit ID to match its 64-bit source, got {}",
        t16.symmetric_containment(&t64)
    );
}
#[test]
fn test_four_bit_freshness_decayed_union_eviction_and_refresh() {
    let mut sketch = FracMinHashId::from_nodes([10, 20]).unwrap();
    let regular_only = FracMinHashId::from_nodes([10]).unwrap();
    let both = FracMinHashId::from_nodes([10, 20]).unwrap();

    // Absent for 15 epochs: node 20's freshness counts down 15 -> 0 (still retained at 0)
    for _ in 0..15 {
        sketch.decayed_union(&regular_only);
    }
    assert_eq!(sketch.contains_node(20), Some(true));

    // Reappearing on epoch 16 refreshes node 20's counter back to 15
    sketch.decayed_union(&both);
    assert_eq!(sketch.contains_node(20), Some(true));

    // Now absent for 16 consecutive epochs (15 -> 0, then 0 -> -1): node 20 is evicted
    for _ in 0..16 {
        sketch.decayed_union(&regular_only);
    }
    assert_eq!(sketch.contains_node(10), Some(true));
    assert_eq!(sketch.contains_node(20), Some(false));
}
