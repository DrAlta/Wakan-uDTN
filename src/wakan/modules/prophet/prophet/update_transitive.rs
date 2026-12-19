use std::collections::HashMap;

use super::get_pred;
use crate::wakan_sim::NodeId;

/// Updates transitive delivery predictabilities P(a,c) via intermediary `via` (b)
/// per RFC 6693 Section 2.1.3:
///   P(a,c) = max(P(a,c)_old, P(a,b) * P(b,c) * beta)
pub fn update_transitive(
    preds: &mut HashMap<NodeId, f64>,
    via: &NodeId,
    neighbor_rib: &HashMap<NodeId, f64>,
    beta: f64,
    p_min: f64,
    self_id: &NodeId,
) {
    // Cannot use ourselves as a transitive intermediary
    if via == self_id {
        return;
    }

    let p_ab = get_pred(preds, self_id, via);
    if p_ab <= 0.0 {
        return;
    }

    let beta = beta.clamp(0.0, 1.0);

    for (c, &p_bc) in neighbor_rib.iter() {
        // Skip self and direct intermediary
        if c == self_id || c == via {
            continue;
        }

        let p_bc = p_bc.clamp(0.0, 1.0);
        let p_new = p_ab * p_bc * beta;

        if p_new < p_min {
            continue;
        }

        let p_old = get_pred(preds, self_id, c);
        if p_new > p_old {
            preds.insert(c.clone(), p_new);
        }
    }
}
