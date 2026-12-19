use super::super::{Bundle, ForwardingStrategy};
use std::cmp::Ordering;

/// Evaluates whether a bundle should be offered to a neighbor under RFC 6693 Section 3.1.
pub fn should_forward(
    strategy: ForwardingStrategy,
    bundle: &Bundle,
    my_p: f64,
    peer_p: f64,
    is_direct_dst: bool,
    nf_max: u32,
    p_thresh: f64,
) -> bool {
    // Always deliver directly to the final destination if reachable
    if is_direct_dst {
        return true;
    }

    // Base GRTR condition: peer must have strictly higher delivery predictability
    if peer_p <= my_p || peer_p <= 0.0 {
        return false;
    }

    match strategy {
        ForwardingStrategy::Grtr => true,
        ForwardingStrategy::Gtmx => bundle.forward_count < nf_max,
        ForwardingStrategy::Gthr => peer_p > p_thresh,
        ForwardingStrategy::GrtrPlus => peer_p > bundle.p_max,
        ForwardingStrategy::GtmxPlus => bundle.forward_count < nf_max && peer_p > bundle.p_max,
        ForwardingStrategy::GrtrSort | ForwardingStrategy::GrtrMax => true,
    }
}

/// Orders candidate bundles according to the configured strategy.
pub fn sort_candidates(
    strategy: ForwardingStrategy,
    candidates: &mut Vec<(&Bundle, f64, f64)>, // (bundle, my_p, peer_p)
) {
    match strategy {
        ForwardingStrategy::GrtrSort => {
            // Descending by predictability gain: P(b,d) - P(a,d)
            candidates.sort_by(|a, b| {
                let diff_a = a.2 - a.1;
                let diff_b = b.2 - b.1;
                diff_b.partial_cmp(&diff_a).unwrap_or(Ordering::Equal)
            });
        }
        ForwardingStrategy::GrtrMax => {
            // Descending by peer's predictability: P(b,d)
            candidates.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(Ordering::Equal));
        }
        _ => {
            // Default FIFO order by creation timestamp
            candidates.sort_by_key(|item| item.0.created_at);
        }
    }
}
