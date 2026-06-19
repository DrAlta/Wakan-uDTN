use std::collections::HashMap;

use super::super::ProphetConfig;
use super::get_pred;
use crate::wakan_sim::{NodeId, Time};

pub fn update_delivery_pred(
    preds: &mut HashMap<NodeId, f64>,
    last_encounter: &mut HashMap<NodeId, Time>,
    now: Time,
    host: &NodeId,
    cfg: &ProphetConfig,
) {
    let sim_time = now as f64;
    let last_enc = last_encounter.get(host).copied().unwrap_or(0) as f64;

    let penc = if last_enc == 0.0 {
        cfg.penc_max
    } else {
        let dt = sim_time - last_enc;
        if dt <= cfg.i_typ {
            cfg.penc_max * (dt / cfg.i_typ)
        } else {
            cfg.penc_max
        }
    };

    let old = get_pred(preds, host);
    let new = old + (1.0 - old) * penc;
    preds.insert(host.clone(), new);
    last_encounter.insert(host.clone(), now);
}
