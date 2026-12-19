use std::collections::HashMap;

use super::super::ProphetConfig;
use super::get_pred;
use crate::wakan_sim::{NodeId, Time};

/// Updates direct delivery predictability P(a,b) upon encountering `host`
/// per RFC 6693 Section 2.1.1:
///   P(a,b) = P(a,b)_old + (1 - P(a,b)_old) * P_enc
/// where:
///   P_enc = P_enc_max * (dt / I_typ)   if 0 <= dt <= I_typ
///   P_enc = P_enc_max                  otherwise (including first encounter)
pub fn update_delivery_pred(
    preds: &mut HashMap<NodeId, f64>,
    last_encounter: &mut HashMap<NodeId, Time>,
    now: Time,
    host: &NodeId,
    self_id: &NodeId,
    cfg: &ProphetConfig,
) {
    // Self-predictability is always 1.0 and should not be updated via encounters
    if host == self_id {
        return;
    }

    let penc = match last_encounter.get(host) {
        None => cfg.penc_max,
        Some(&last_enc) => {
            if now <= last_enc {
                0.0
            } else {
                let dt = (now - last_enc) as f64;
                if cfg.i_typ > 0.0 && dt <= cfg.i_typ {
                    cfg.penc_max * (dt / cfg.i_typ)
                } else {
                    cfg.penc_max
                }
            }
        }
    };

    let old = get_pred(preds, self_id, host);
    let new = (old + (1.0 - old) * penc).clamp(0.0, 1.0);
    preds.insert(host.clone(), new);
    last_encounter.insert(host.clone(), now);
}
