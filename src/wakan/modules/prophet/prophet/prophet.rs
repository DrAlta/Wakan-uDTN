use std::collections::{HashMap, HashSet};

use crate::{
    wakan::modules::prophet::{
        prophet::{age_preds, get_pred, update_delivery_pred, update_transitive},
        NeighborPhase, NeighborState,
    },
    wakan_sim::{NodeId, Radio, Time, Transmission},
};

use super::super::{Bundle, BundleId, ProphetConfig, ProphetPacket};

#[derive(Debug, Clone)]
pub struct Prophet {
    id: NodeId,
    // delivery predictabilities P(a,b)
    preds: HashMap<NodeId, f64>,
    last_encounter: HashMap<NodeId, Time>,
    last_age_update: Time,

    // per-neighbor state
    neighbors: HashMap<NodeId, NeighborState>,

    // local bundles
    bundles: HashMap<BundleId, Bundle>,
    delivered: HashSet<BundleId>,

    // per-tick send guard
    sent_this_tick: HashSet<(NodeId, BundleId)>,

    // local bundle id counter
    next_bundle_id: u64,

    // timers
    next_hello: Time,
    next_rib: Time,

    cfg: ProphetConfig,
}

impl Prophet {
    pub fn new_with_config(id: NodeId, cfg: ProphetConfig) -> Self {
        Self {
            id,
            preds: HashMap::new(),
            last_encounter: HashMap::new(),
            last_age_update: 0,
            neighbors: HashMap::new(),
            bundles: HashMap::new(),
            delivered: HashSet::new(),
            sent_this_tick: HashSet::new(),
            next_bundle_id: 0,
            next_hello: 0,
            next_rib: 0,
            cfg,
        }
    }

    fn neighbor_mut(&mut self, nid: &NodeId) -> &mut NeighborState {
        self.neighbors
            .entry(nid.clone())
            .or_insert_with(NeighborState::new)
    }

    pub fn create_bundle(&mut self, now: Time, dst: NodeId) -> Bundle {
        let id = BundleId(self.next_bundle_id);
        self.next_bundle_id += 1;
        let b = Bundle {
            id,
            src: self.id.clone(),
            dst,
            created_at: now,
        };
        self.bundles.insert(id, b.clone());
        b
    }

    fn build_rib_dict_and_entries(&self) -> (Vec<NodeId>, Vec<(u16, f64)>) {
        // Simple: dict is just all known NodeIds in preds
        let mut dict: Vec<NodeId> = self.preds.keys().cloned().collect();
        dict.sort();
        let mut entries = Vec::new();
        for (idx, nid) in dict.iter().enumerate() {
            let p = get_pred(&self.preds, nid);
            if p > 0.0 {
                entries.push((idx as u16, p));
            }
        }
        (dict, entries)
    }

    fn handle_hello(&mut self, now: Time, from: &NodeId, _version: u8) {
        update_delivery_pred(
            &mut self.preds,
            &mut self.last_encounter,
            now,
            from,
            &self.cfg,
        );

        let n = self.neighbor_mut(from);
        n.last_hello = now;
        n.last_contact = now;
        if n.phase == NeighborPhase::Idle {
            n.phase = NeighborPhase::HelloExchanged;
        }
    }

    fn handle_rib_dict(&mut self, now: Time, from: &NodeId, dict: &[NodeId]) {
        update_delivery_pred(
            &mut self.preds,
            &mut self.last_encounter,
            now,
            from,
            &self.cfg,
        );

        let n = self.neighbor_mut(from);
        n.last_contact = now;
        n.rib_dict = dict.to_vec();
        if n.phase == NeighborPhase::HelloExchanged {
            n.phase = NeighborPhase::RibDictSent;
        }
    }

    fn handle_rib(&mut self, now: Time, from: &NodeId, entries: &[(u16, f64)]) {
        update_delivery_pred(
            &mut self.preds,
            &mut self.last_encounter,
            now,
            from,
            &self.cfg,
        );

        let neighbor_rib = {
            let n = self.neighbor_mut(from);
            n.last_contact = now;

            n.rib.clear();
            for (idx, p) in entries.iter() {
                if let Some(nid) = n.rib_dict.get(*idx as usize) {
                    n.rib.insert(nid.clone(), *p);
                }
            }

            if n.phase == NeighborPhase::RibDictSent {
                n.phase = NeighborPhase::RibSent;
            }

            n.rib.clone()
        };

        update_transitive(
            &mut self.preds,
            from,
            &neighbor_rib,
            self.cfg.beta,
            &self.id,
        );
    }

    fn handle_bundle_offer(
        &mut self,
        now: Time,
        from: &NodeId,
        bundles: &[BundleId],
    ) -> Vec<BundleId> {
        update_delivery_pred(
            &mut self.preds,
            &mut self.last_encounter,
            now,
            from,
            &self.cfg,
        );

        {
            let n = self.neighbor_mut(from);
            n.last_contact = now;
            if n.phase == NeighborPhase::RibSent {
                n.phase = NeighborPhase::OffersExchanged;
            }
        }

        let mut accepted = Vec::new();
        for bid in bundles {
            if self.delivered.contains(bid) {
                continue;
            }
            if !self.bundles.contains_key(bid) {
                accepted.push(*bid);
            }
        }

        accepted
    }

    fn handle_bundle_response(&mut self, now: Time, from: &NodeId, accepted: &[BundleId]) {
        {
            let n = self.neighbor_mut(from);
            n.last_contact = now;
            n.accepted_bundles.extend(accepted.iter().copied());
        }

        update_delivery_pred(
            &mut self.preds,
            &mut self.last_encounter,
            now,
            from,
            &self.cfg,
        );
    }

    fn handle_data(&mut self, now: Time, from: &NodeId, bundle: &Bundle) {
        {
            let n = self.neighbor_mut(from);
            n.last_contact = now;
        }

        update_delivery_pred(
            &mut self.preds,
            &mut self.last_encounter,
            now,
            from,
            &self.cfg,
        );

        if self.delivered.contains(&bundle.id) {
            return;
        }

        if !self.bundles.contains_key(&bundle.id) {
            self.bundles.insert(bundle.id, bundle.clone());
        }

        if bundle.dst == self.id {
            self.delivered.insert(bundle.id);
        }
    }

    fn build_periodic_control(
        &mut self,
        now: Time,
        transmissions: &mut Vec<Transmission<ProphetPacket>>,
    ) {
        if now >= self.next_hello {
            let pkt = ProphetPacket::Hello {
                from: self.id.clone(),
                version: 2,
            };
            transmissions.push(Transmission::new(now + 1, pkt, Radio::from(0)));
            self.next_hello = now + self.cfg.hello_interval;
        }

        if now >= self.next_rib {
            age_preds(&mut self.preds, &mut self.last_age_update, now, &self.cfg);
            let (dict, entries) = self.build_rib_dict_and_entries();

            let dict_pkt = ProphetPacket::RibDict {
                from: self.id.clone(),
                dict: dict.clone(),
            };
            transmissions.push(Transmission::new(now + 1, dict_pkt, Radio::from(0)));

            let rib_pkt = ProphetPacket::Rib {
                from: self.id.clone(),
                entries,
            };
            transmissions.push(Transmission::new(now + 2, rib_pkt, Radio::from(0)));

            self.next_rib = now + self.cfg.rib_interval;
        }
    }

    fn build_offers_and_data(
        &mut self,
        now: Time,
        neighbors_this_tick: &HashSet<NodeId>,
        transmissions: &mut Vec<Transmission<ProphetPacket>>,
    ) {
        // First: send offers
        for neighbor in neighbors_this_tick.iter() {
            let n = match self.neighbors.get(neighbor) {
                Some(s) => s,
                None => continue,
            };

            // Only offer if we have RIB exchange done
            if n.phase < NeighborPhase::RibSent {
                continue;
            }

            let mut offered: Vec<BundleId> = Vec::new();

            for bundle in self.bundles.values() {
                if self.delivered.contains(&bundle.id) {
                    continue;
                }

                if self.sent_this_tick.contains(&(neighbor.clone(), bundle.id)) {
                    continue;
                }

                // GRTR / GRTR+
                let my_p = get_pred(&self.preds, &bundle.dst);
                let neighbor_p = n.rib.get(&bundle.dst).copied().unwrap_or(0.0);

                let should_offer = if bundle.dst == *neighbor {
                    // GRTR+ : always offer if neighbor is destination
                    true
                } else {
                    neighbor_p > my_p && neighbor_p > 0.0
                };

                if should_offer {
                    offered.push(bundle.id);
                }
            }

            if !offered.is_empty() {
                let pkt = ProphetPacket::BundleOffer {
                    from: self.id.clone(),
                    bundles: offered.clone(),
                };
                transmissions.push(Transmission::new(now + 1, pkt, Radio::from(0)));
            }
        }

        // Second: send data for accepted bundles
        for neighbor in neighbors_this_tick.iter() {
            let n = match self.neighbors.get(neighbor) {
                Some(s) => s,
                None => continue,
            };

            for bid in n.accepted_bundles.iter() {
                if let Some(bundle) = self.bundles.get(bid) {
                    if self.sent_this_tick.contains(&(neighbor.clone(), *bid)) {
                        continue;
                    }
                    let pkt = ProphetPacket::Data {
                        from: self.id.clone(),
                        bundle: bundle.clone(),
                    };
                    transmissions.push(Transmission::new(now + 2, pkt, Radio::from(0)));
                    self.sent_this_tick.insert((neighbor.clone(), *bid));
                }
            }
        }
    }
}
