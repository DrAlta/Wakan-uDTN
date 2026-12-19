use std::collections::HashMap;

use crate::wakan_sim::NodeId;

/// Returns the delivery predictability P(self_id, host) per RFC 6693 Section 2.1.
/// Returns 1.0 if `host == self_id`, and 0.0 if `host` is not in the table.
pub fn get_pred(preds: &HashMap<NodeId, f64>, self_id: &NodeId, host: &NodeId) -> f64 {
    if host == self_id {
        return 1.0;
    }
    preds.get(host).copied().unwrap_or(0.0).clamp(0.0, 1.0)
}
