use std::collections::HashMap;

use crate::wakan_sim::NodeId;

pub fn get_pred(preds: &HashMap<NodeId, f64>, host: &NodeId) -> f64 {
    *preds.get(host).unwrap_or(&0.0)
}
