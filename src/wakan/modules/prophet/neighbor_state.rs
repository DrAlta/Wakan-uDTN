use std::collections::{HashMap, HashSet};

use crate::wakan_sim::{NodeId, Time};

use super::{BundleId, NeighborPhase};

#[derive(Debug, Clone)]
pub struct NeighborState {
    pub phase: NeighborPhase,
    pub encounter_recorded: bool,
    pub last_hello: Option<Time>,
    pub last_contact: Time,
    pub peer_timer: Time, // Advertised Hello timer from neighbor
    pub rib_dict: Vec<NodeId>,
    pub rib: HashMap<NodeId, f64>,
    pub rib_received: bool,
    pub next_rib: Time,
    pub pending_offers: HashSet<BundleId>,
    pub accepted_bundles: HashSet<BundleId>,
}

impl NeighborState {
    pub fn new() -> Self {
        Self {
            phase: NeighborPhase::Down,
            encounter_recorded: false,
            last_hello: None,
            last_contact: 0,
            peer_timer: 0,
            rib_dict: Vec::new(),
            rib: HashMap::new(),
            rib_received: false,
            next_rib: 0,
            pending_offers: HashSet::new(),
            accepted_bundles: HashSet::new(),
        }
    }

    pub fn reset(&mut self) {
        self.phase = NeighborPhase::Down;
        self.encounter_recorded = false;
        self.rib_dict.clear();
        self.rib.clear();
        self.rib_received = false;
        self.next_rib = 0;
        self.pending_offers.clear();
        self.accepted_bundles.clear();
    }
}
