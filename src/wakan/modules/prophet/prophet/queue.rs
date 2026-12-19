use super::super::{Bundle, BundleId, QueuePolicy};
use crate::{
    wakan::modules::prophet::prophet::get_pred,
    wakan_sim::{NodeId, Time},
};
use std::cmp::Ordering;
use std::collections::HashMap;

/// Updates bundle metadata (NF, P_max, FP) upon successful forwarding per RFC 6693 Section 3.2.
pub fn record_bundle_forwarded(bundle: &mut Bundle, peer_p: f64, policy: QueuePolicy) {
    bundle.forward_count += 1;
    if peer_p > bundle.p_max {
        bundle.p_max = peer_p;
    }

    match policy {
        QueuePolicy::Mopr => {
            bundle.fp += peer_p;
        }
        QueuePolicy::LinearMopr => {
            // Linearly weighted favorability using forward count as weight
            bundle.fp += (bundle.forward_count as f64) * peer_p;
        }
        _ => {}
    }
}

/// Selects one bundle to evict when the local buffer exceeds capacity.
pub fn evict_one(
    bundles: &mut HashMap<BundleId, Bundle>,
    preds: &HashMap<NodeId, f64>,
    self_id: &NodeId,
    now: Time,
    policy: QueuePolicy,
) -> Option<BundleId> {
    let victim_id = match policy {
        QueuePolicy::Fifo => bundles.values().min_by_key(|b| b.created_at).map(|b| b.id),

        QueuePolicy::Mofo => bundles
            .values()
            .max_by_key(|b| b.forward_count)
            .map(|b| b.id),

        QueuePolicy::Mopr | QueuePolicy::LinearMopr => bundles
            .values()
            .max_by(|a, b| a.fp.partial_cmp(&b.fp).unwrap_or(Ordering::Equal))
            .map(|b| b.id),

        QueuePolicy::Shli => bundles
            .values()
            .min_by_key(|b| {
                let expiry = b.created_at.saturating_add(b.ttl);
                expiry.saturating_sub(now)
            })
            .map(|b| b.id),

        QueuePolicy::Lepr => bundles
            .values()
            .min_by(|a, b| {
                let pa = get_pred(preds, self_id, &a.dst);
                let pb = get_pred(preds, self_id, &b.dst);
                pa.partial_cmp(&pb).unwrap_or(Ordering::Equal)
            })
            .map(|b| b.id),
    };

    if let Some(id) = victim_id {
        bundles.remove(&id);
    }
    victim_id
}
