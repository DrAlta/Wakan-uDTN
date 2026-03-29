use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::wakan::{NodeId, Radio, RecievedTime, Time, Transmission, WirelessNode};

use super::{Bundle, BundleId, ProphetPacket};

/// PRoPHETv2 router implementing the WirelessNode interface
#[derive(Debug, Clone)]
pub struct ProphetNode {
    pub id: NodeId,

    /// Delivery predictabilities P(a,b)
    preds: HashMap<NodeId, f64>,
    /// Last encounter time with each neighbor
    last_encounter: HashMap<NodeId, Time>,
    /// Last time we aged the delivery predictabilities
    last_age_update: Time,

    /// Neighbor RIBs (their delivery predictabilities)
    neighbor_ribs: HashMap<NodeId, HashMap<NodeId, f64>>,

    /// Bundles we currently store
    bundles: HashMap<BundleId, Bundle>,
    /// Bundles we have already delivered (to avoid re-processing)
    delivered: HashSet<BundleId>,

    /// For avoiding sending the same bundle to the same neighbor repeatedly in one tick
    sent_this_tick: HashSet<(NodeId, BundleId)>,

    /// Local bundle id counter
    next_bundle_id: u64,

    /// Next scheduled hello / RIB times
    next_hello: Time,
    next_rib: Time,

    /// Configuration parameters (adapted from Java implementation)
    seconds_in_time_unit: f64,
    beta: f64,
    gamma: f64,
    penc_max: f64,
    i_typ: f64,
    hello_interval: Time,
    rib_interval: Time,
}

impl ProphetNode {
    fn default_beta() -> f64 {
        0.9
    }

    fn default_gamma() -> f64 {
        // Same constant as Java: 0.999885791
        0.999_885_791
    }

    fn default_penc_max() -> f64 {
        0.5
    }

    fn default_i_typ() -> f64 {
        1800.0
    }

    fn default_seconds_in_time_unit() -> f64 {
        // You can tune this; 1.0 means "age per second"
        1.0
    }

    fn default_hello_interval() -> Time {
        10
    }

    fn default_rib_interval() -> Time {
        30
    }
    fn get_pred_for(&self,host: &NodeId) -> f64 {
        *self.preds.get(host).unwrap_or(&0.0)
    }

    fn update_delivery_pred_for(&mut self, now: Time, host: &NodeId) {
        let sim_time = now as f64;
        let last_enc = self.last_encounter.get(host).copied().unwrap_or(0) as f64;

        let penc = if last_enc == 0.0 {
            self.penc_max
        } else {
            let dt = sim_time - last_enc;
            if dt <= self.i_typ {
                self.penc_max * (dt / self.i_typ)
            } else {
                self.penc_max
            }
        };

        let old = self.get_pred_for(host);
        let new = old + (1.0 - old) * penc;
        self.preds.insert(host.clone(), new);
        self.last_encounter.insert(host.clone(), now);
    }

    fn update_transitive_preds(&mut self, now: Time, via: &NodeId) {
        let p_ab = self.get_pred_for(via); // P(a,b)
        let others = match self.neighbor_ribs.get(via) {
            Some(m) => m,
            None => return,
        };

        for (c, p_bc) in others.iter() {
            if c == &self.id {
                continue;
            }
            let p_old = self.get_pred_for(c);
            let p_new = p_ab * p_bc * self.beta;
            if p_new > p_old {
                self.preds.insert(c.clone(), p_new);
            }
        }
    }

    fn age_delivery_preds(&mut self, now: Time) {
        if now <= self.last_age_update {
            return;
        }
        let dt = (now - self.last_age_update) as f64 / self.seconds_in_time_unit;
        if dt <= 0.0 {
            return;
        }
        let mult = self.gamma.powf(dt);
        for v in self.preds.values_mut() {
            *v *= mult;
        }
        self.last_age_update = now;
    }

    /// Create a new local bundle (for application use)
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
}

impl WirelessNode<ProphetPacket> for ProphetNode {
    fn tick(
        &mut self,
        now: Time,
        recieved_packets: Vec<(RecievedTime, Rc<ProphetPacket>, Radio)>,
    ) -> Result<Vec<Transmission<ProphetPacket>>, String> {
        self.sent_this_tick.clear();
        self.age_delivery_preds(now);

        let mut transmissions: Vec<Transmission<ProphetPacket>> = Vec::new();
        let mut neighbors_this_tick: HashSet<NodeId> = HashSet::new();

        // Periodic Hello and RIB
        if now >= self.next_hello {
            let pkt = ProphetPacket::Hello { from: self.id.clone() };
            transmissions.push(Transmission::new(now + 1, pkt, Radio::from(0)));
            self.next_hello = now + self.hello_interval;
        }

        if now >= self.next_rib {
            let preds_vec: Vec<(NodeId, f64)> = {
                self.age_delivery_preds(now);
                self.preds.iter().map(|(k, v)| (k.clone(), *v)).collect()
            };
            let pkt = ProphetPacket::RIB {
                from: self.id.clone(),
                preds: preds_vec,
            };
            transmissions.push(Transmission::new(now + 1, pkt, Radio::from(0)));
            self.next_rib = now + self.rib_interval;
        }

        // Process received packets
        for (_rt, packet_rc, _radio) in recieved_packets.into_iter() {
            match packet_rc.as_ref() {
                ProphetPacket::Hello { from } => {
                    neighbors_this_tick.insert(from.clone());
                    self.update_delivery_pred_for(now, from);
                }
                ProphetPacket::RIB { from, preds } => {
                    neighbors_this_tick.insert(from.clone());
                    self.update_delivery_pred_for(now, from);
                    let mut map = HashMap::new();
                    for (n, p) in preds.iter() {
                        map.insert(n.clone(), *p);
                    }
                    self.neighbor_ribs.insert(from.clone(), map);
                    self.update_transitive_preds(now, from);
                }
                ProphetPacket::Data { from, bundle } => {
                    neighbors_this_tick.insert(from.clone());
                    self.update_delivery_pred_for(now, from);

                    if self.delivered.contains(&bundle.id) {
                        continue;
                    }

                    if !self.bundles.contains_key(&bundle.id) {
                        self.bundles.insert(bundle.id, bundle.clone());
                    }

                    if bundle.dst == self.id {
                        // Delivered here
                        self.delivered.insert(bundle.id);
                    }
                }
            }
        }

        // Forwarding decisions (GRTR-like)
        for neighbor in neighbors_this_tick.iter().cloned() {
            // For each bundle we hold, decide whether to forward to this neighbor
            //let neighbor_pred_map = self.neighbor_ribs.get(&neighbor);

            for bundle in self.bundles.values() {
                if self.delivered.contains(&bundle.id) {
                    continue;
                }

                // Avoid sending the same bundle to the same neighbor multiple times in this tick
                if self.sent_this_tick.contains(&(neighbor.clone(), bundle.id)) {
                    continue;
                }

                // If neighbor is the destination, always send
                let should_send = if bundle.dst == neighbor {
                    true
                } else {
                    // Otherwise, send only if neighbor has higher delivery predictability
                    let my_p = self.get_pred_for(&bundle.dst);
                    let neighbor_p = self.neighbor_ribs.get(&neighbor)
                        .and_then(|m| m.get(&bundle.dst))
                        .copied()
                        .unwrap_or(0.0);
                    neighbor_p >= my_p && neighbor_p > 0.0
                };

                if should_send {
                    let pkt = ProphetPacket::Data {
                        from: self.id.clone(),
                        bundle: bundle.clone(),
                    };
                    transmissions.push(Transmission::new(now + 1, pkt, Radio::from(0)));
                    self.sent_this_tick.insert((neighbor.clone(), bundle.id));
                }
            }
        }

        Ok(transmissions)
    }

    fn new(id: NodeId) -> Self {
        Self {
            id,
            preds: HashMap::new(),
            last_encounter: HashMap::new(),
            last_age_update: 0,
            neighbor_ribs: HashMap::new(),
            bundles: HashMap::new(),
            delivered: HashSet::new(),
            sent_this_tick: HashSet::new(),
            next_bundle_id: 0,
            next_hello: 0,
            next_rib: 0,
            seconds_in_time_unit: Self::default_seconds_in_time_unit(),
            beta: Self::default_beta(),
            gamma: Self::default_gamma(),
            penc_max: Self::default_penc_max(),
            i_typ: Self::default_i_typ(),
            hello_interval: Self::default_hello_interval(),
            rib_interval: Self::default_rib_interval(),
        }
    }
}
