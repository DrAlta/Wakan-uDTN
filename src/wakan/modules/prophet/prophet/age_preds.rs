use crate::wakan_sim::{NodeId, Time};
use std::collections::HashMap;

use super::super::ProphetConfig;

pub fn age_preds(
    preds: &mut HashMap<NodeId, f64>,
    last_age_update: &mut Time,
    now: Time,
    cfg: &ProphetConfig,
) {
    if now <= *last_age_update {
        return;
    }
    let dt = (now - *last_age_update) as f64 / cfg.seconds_in_time_unit;
    if dt <= 0.0 {
        return;
    }
    let mult = cfg.gamma.powf(dt);
    for v in preds.values_mut() {
        *v *= mult;
    }
    *last_age_update = now;
}
