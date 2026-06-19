use std::collections::HashMap;

use super::get_pred;
use crate::wakan_sim::NodeId;

pub fn update_transitive(
    preds: &mut HashMap<NodeId, f64>,
    via: &NodeId,
    neighbor_rib: &HashMap<NodeId, f64>,
    beta: f64,
    self_id: &NodeId,
) {
    let p_ab = get_pred(preds, via);
    for (c, p_bc) in neighbor_rib.iter() {
        if c == self_id {
            continue;
        }
        let p_old = get_pred(preds, c);
        let p_new = p_ab * p_bc * beta;
        if p_new > p_old {
            preds.insert(c.clone(), p_new);
        }
    }
}
