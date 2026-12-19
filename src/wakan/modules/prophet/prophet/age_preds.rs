use super::super::ProphetConfig;
use crate::wakan_sim::{NodeId, Time};
use std::collections::HashMap;

/// Ages all delivery predictabilities according to RFC 6693 Section 2.1.2:
/// P(a,b) = P(a,b)_old * gamma^k, where k = (now - last_age_update) / seconds_in_time_unit.
/// Entries that decay below `cfg.p_min` are pruned to keep the RIB compact.
pub fn age_preds(
    preds: &mut HashMap<NodeId, f64>,
    last_age_update: &mut Option<Time>,
    now: Time,
    self_id: &NodeId,
    cfg: &ProphetConfig,
) {
    let prev = match *last_age_update {
        Some(t) => t,
        None => {
            *last_age_update = Some(now);
            return;
        }
    };

    if now <= prev {
        return;
    }

    let k = (now - prev) as f64 / cfg.seconds_in_time_unit;
    if k <= 0.0 {
        return;
    }

    let mult = cfg.gamma.powf(k);

    preds.retain(|nid, p| {
        if nid == self_id {
            *p = 1.0;
            return true;
        }
        *p *= mult;
        *p >= cfg.p_min
    });

    *last_age_update = Some(now);
}
