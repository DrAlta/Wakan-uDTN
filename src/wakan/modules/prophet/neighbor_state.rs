use std::collections::{HashMap, HashSet};

use crate::wakan_sim::{NodeId, Time};

use super::{BundleId, NeighborPhase};

#[derive(Debug, Clone)]
pub struct NeighborState {
    pub phase: NeighborPhase,
    pub last_hello: Time,
    pub last_contact: Time,
    // dictionary and rib as seen from neighbor
    pub rib_dict: Vec<NodeId>,
    pub rib: HashMap<NodeId, f64>,
    // bundles we know neighbor has accepted
    pub accepted_bundles: HashSet<BundleId>,
}

impl NeighborState {
    pub fn new() -> Self {
        Self {
            phase: NeighborPhase::Idle,
            last_hello: 0,
            last_contact: 0,
            rib_dict: Vec::new(),
            rib: HashMap::new(),
            accepted_bundles: HashSet::new(),
        }
    }
}
