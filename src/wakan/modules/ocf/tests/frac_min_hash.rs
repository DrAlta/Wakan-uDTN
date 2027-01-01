use super::*;

use crate::wakan::modules::frac_min_hash::FracMinHashId;


#[test]
fn test_fmh_wifi_stays_asleep_during_idle_encounters() {
    run_wifi_stays_asleep_during_idle_encounters::<FracMinHashId>();
}

#[test]
fn test_fmh_forged_wifi_delivery_for_direct_node_and_pubsub_clique() {
    run_forged_wifi_delivery_for_direct_node_and_pubsub_clique::<FracMinHashId>();
}

#[test]
fn test_fmh_multihop_cooperative_bidding_and_delivery_receipt_despawn() {
    run_multihop_cooperative_bidding_and_delivery_receipt_despawn::<FracMinHashId>();
}

#[test]
fn test_fmh_proactive_contact_forging_from_lora_beacon_trail() {
    run_proactive_contact_forging_from_lora_beacon_trail::<FracMinHashId>();
}

#[test]
fn test_fmh_asymmetric_clique_containment_in_large_crowd() {
    run_asymmetric_clique_containment_in_large_crowd::<FracMinHashId>();
}