use super::*;

use crate::wakan::modules::conflu_sketch::ConfluSketch;

#[test]
fn test_setsketch_wifi_stays_asleep_during_idle_encounters() {
    run_wifi_stays_asleep_during_idle_encounters::<ConfluSketch>();
}

#[test]
fn test_setsketch_forged_wifi_delivery_for_direct_node_and_pubsub_clique() {
    run_forged_wifi_delivery_for_direct_node_and_pubsub_clique::<ConfluSketch>();
}

#[test]
fn test_setsketch_multihop_cooperative_bidding_and_delivery_receipt_despawn() {
    run_multihop_cooperative_bidding_and_delivery_receipt_despawn::<ConfluSketch>();
}

#[test]
fn test_setsketch_proactive_contact_forging_from_lora_beacon_trail() {
    run_proactive_contact_forging_from_lora_beacon_trail::<ConfluSketch>();
}

#[test]
fn test_setsketch_asymmetric_clique_containment_in_large_crowd() {
    run_asymmetric_clique_containment_in_large_crowd::<ConfluSketch>();
}
