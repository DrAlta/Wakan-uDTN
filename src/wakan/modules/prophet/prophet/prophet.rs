#![allow(dead_code)]
use std::collections::{HashMap, HashSet};

use crate::{
    wakan::modules::prophet::{
        prophet::{
            age_preds,
            forwarding::{should_forward, sort_candidates},
            get_pred,
            queue::{evict_one, record_bundle_forwarded},
            update_delivery_pred, update_transitive,
        },
        Bundle, BundleId, BundleOfferEntry, BundleResponseEntry, ErrorCode, HelloFlag,
        NeighborPhase, NeighborState, ProphetConfig, ProphetPacket,
    },
    wakan_sim::{NodeId, Time, Transmission},
};

#[derive(Debug, Clone)]
pub struct Prophet {
    pub id: NodeId,
    // delivery predictabilities P(a,b)
    pub preds: HashMap<NodeId, f64>,
    pub last_encounter: HashMap<NodeId, Time>,
    pub last_age_update: Option<Time>,

    // per-neighbor state
    pub neighbors: HashMap<NodeId, NeighborState>,

    // local bundles
    pub bundles: HashMap<BundleId, Bundle>,
    pub delivered: HashSet<BundleId>,

    // per-tick send guard
    pub sent_this_tick: HashSet<(NodeId, BundleId)>,

    // local bundle id counter
    pub next_bundle_id: u64,

    // timers
    pub next_hello: Time,

    pub cfg: ProphetConfig,
}

impl Prophet {
    pub fn new_with_config(id: NodeId, cfg: ProphetConfig) -> Self {
        Self {
            id,
            preds: HashMap::new(),
            last_encounter: HashMap::new(),
            last_age_update: None,
            neighbors: HashMap::new(),
            bundles: HashMap::new(),
            delivered: HashSet::new(),
            sent_this_tick: HashSet::new(),
            next_bundle_id: 0,
            next_hello: 0,
            cfg,
        }
    }

    fn neighbor_mut(&mut self, nid: &NodeId) -> &mut NeighborState {
        self.neighbors
            .entry(nid.clone())
            .or_insert_with(NeighborState::new)
    }

    fn build_rib_dict_and_entries(&self) -> (Vec<NodeId>, Vec<(u16, f64)>) {
        let mut dict: Vec<NodeId> = self.preds.keys().cloned().collect();
        dict.sort();
        let mut entries = Vec::new();
        for (idx, nid) in dict.iter().enumerate() {
            let p = get_pred(&self.preds, &self.id, nid);
            if p > 0.0 {
                entries.push((idx as u16, p));
            }
        }
        (dict, entries)
    }
    /// Main simulation step called once per tick.
    pub fn tick(
        &mut self,
        now: Time,
        incoming: Vec<ProphetPacket>,
        visible_neighbors: &HashSet<NodeId>,
    ) -> Vec<Transmission<ProphetPacket>> {
        let mut transmissions = Vec::new();
        self.sent_this_tick.clear();

        // 1. Age predictabilities and prune entries below P_min
        self.age_and_prune(now);

        // 2. Evict expired bundles based on TTL
        self.bundles
            .retain(|_, b| now.saturating_sub(b.created_at) < b.ttl);

        // 3. Expire stale neighbor sessions that exceeded link_timeout
        for (nid, state) in self.neighbors.iter_mut() {
            if state.phase != NeighborPhase::Down
                && now.saturating_sub(state.last_contact) > self.cfg.link_timeout
            {
                state.reset();
                // Remove from visible check if needed; state is now Down
                let _ = nid;
            }
        }

        // 4. Process all incoming packets from the convergence layer
        for pkt in incoming {
            self.handle_packet(now, pkt, &mut transmissions);
        }

        // 5. Drive Hello handshake and keepalives for active/visible neighbors
        self.drive_hellos(now, visible_neighbors, &mut transmissions);

        // 6. Exchange RIBs and Bundles with Established neighbors
        self.drive_information_exchange(now, visible_neighbors, &mut transmissions);

        transmissions
    }

    pub fn age_and_prune(&mut self, now: Time) {
        age_preds(
            &mut self.preds,
            &mut self.last_age_update,
            now,
            &self.id,
            &self.cfg,
        );
        self.preds.retain(|_, p| *p >= self.cfg.p_min);
    }

    pub fn record_encounter_if_needed(&mut self, now: Time, peer: &NodeId) {
        let already_recorded = self
            .neighbors
            .get(peer)
            .map(|n| n.encounter_recorded)
            .unwrap_or(false);

        if !already_recorded {
            self.age_and_prune(now);
            update_delivery_pred(
                &mut self.preds,
                &mut self.last_encounter,
                now,
                peer,
                &self.id,
                &self.cfg,
            );
            self.neighbor_mut(peer).encounter_recorded = true;
        }
    }

    fn handle_packet(
        &mut self,
        now: Time,
        pkt: ProphetPacket,
        out: &mut Vec<Transmission<ProphetPacket>>,
    ) {
        match pkt {
            ProphetPacket::Hello {
                from,
                version,
                flag,
                timer,
            } => self.handle_hello(now, &from, version, flag, timer, out),

            ProphetPacket::RibDict { from, dict } => {
                if self.is_established(&from) {
                    let n = self.neighbor_mut(&from);
                    n.last_contact = now;
                    n.rib_dict = dict;
                }
            }

            ProphetPacket::Rib { from, entries } => {
                if self.is_established(&from) {
                    self.handle_rib(now, &from, &entries);
                }
            }

            ProphetPacket::BundleOffer { from, offers } => {
                if self.is_established(&from) {
                    let responses = self.handle_bundle_offer(now, &from, &offers);
                    if !responses.is_empty() {
                        let resp = ProphetPacket::BundleResponse {
                            from: self.id.clone(),
                            responses,
                        };
                        out.push(Transmission::new(now + 1, resp));
                    }
                }
            }

            ProphetPacket::BundleResponse { from, responses } => {
                if self.is_established(&from) {
                    self.handle_bundle_response(now, &from, &responses);
                }
            }

            ProphetPacket::Data { from, bundle } => {
                if self.is_established(&from) {
                    let bid = bundle.id;
                    let accepted = self.handle_data(now, &from, &bundle);
                    let ack = ProphetPacket::DataAck {
                        from: self.id.clone(),
                        bundle_id: bid,
                        success: accepted,
                    };
                    out.push(Transmission::new(now + 1, ack));
                }
            }

            ProphetPacket::DataAck {
                from,
                bundle_id,
                success,
            } => {
                if let Some(n) = self.neighbors.get_mut(&from) {
                    n.last_contact = now;
                    if success {
                        n.accepted_bundles.remove(&bundle_id);
                        if let Some(b) = self.bundles.get_mut(&bundle_id) {
                            let peer_p = n.rib.get(&b.dst).copied().unwrap_or(0.0);
                            record_bundle_forwarded(b, peer_p, self.cfg.queue_policy);
                        }
                    }
                }
            }

            ProphetPacket::Error { from, .. } => {
                self.neighbor_mut(&from).reset();
            }
        }
    }

    fn handle_hello(
        &mut self,
        now: Time,
        from: &NodeId,
        version: u8,
        flag: HelloFlag,
        timer: u8,
        out: &mut Vec<Transmission<ProphetPacket>>,
    ) {
        if version != 1 && version != 2 {
            let err = ProphetPacket::Error {
                from: self.id.clone(),
                code: ErrorCode::VersionMismatch,
            };
            out.push(Transmission::new(now + 1, err));
            return;
        }

        let timer_units = (self.cfg.hello_interval.min(255)) as u8;
        let current_phase = self.neighbor_mut(from).phase;

        match (current_phase, flag) {
            // Peer restarted while we thought link was Established -> reset and reply SYNACK
            (NeighborPhase::Established, HelloFlag::Syn) => {
                let n = self.neighbor_mut(from);
                n.reset();
                n.phase = NeighborPhase::SynRcvd;
                n.last_contact = now;
                n.peer_timer = timer as Time;

                let reply = ProphetPacket::Hello {
                    from: self.id.clone(),
                    version,
                    flag: HelloFlag::SynAck,
                    timer: timer_units,
                };
                out.push(Transmission::new(now + 1, reply));
            }

            // Unexpected SynAck while Down or Ack while SynSent -> force reset with RSTACK
            (NeighborPhase::Down, HelloFlag::SynAck) | (NeighborPhase::SynSent, HelloFlag::Ack) => {
                let rst = ProphetPacket::Hello {
                    from: self.id.clone(),
                    version,
                    flag: HelloFlag::RstAck,
                    timer: timer_units,
                };
                out.push(Transmission::new(now + 1, rst));
            }

            // Peer initiates handshake -> reply SYNACK
            (
                NeighborPhase::Down | NeighborPhase::SynSent | NeighborPhase::SynRcvd,
                HelloFlag::Syn,
            ) => {
                let n = self.neighbor_mut(from);
                n.phase = NeighborPhase::SynRcvd;
                n.last_contact = now;
                n.peer_timer = timer as Time;

                let reply = ProphetPacket::Hello {
                    from: self.id.clone(),
                    version,
                    flag: HelloFlag::SynAck,
                    timer: timer_units,
                };
                out.push(Transmission::new(now + 1, reply));
            }

            // Peer accepted our SYN -> link Established, reply ACK
            (NeighborPhase::SynSent | NeighborPhase::SynRcvd, HelloFlag::SynAck) => {
                {
                    let n = self.neighbor_mut(from);
                    n.phase = NeighborPhase::Established;
                    n.last_contact = now;
                    n.peer_timer = timer as Time;
                }
                self.record_encounter_if_needed(now, from);

                let reply = ProphetPacket::Hello {
                    from: self.id.clone(),
                    version,
                    flag: HelloFlag::Ack,
                    timer: timer_units,
                };
                out.push(Transmission::new(now + 1, reply));
            }

            // Peer confirms our SYNACK -> link Established
            (NeighborPhase::SynRcvd, HelloFlag::Ack) => {
                {
                    let n = self.neighbor_mut(from);
                    n.phase = NeighborPhase::Established;
                    n.last_contact = now;
                    n.peer_timer = timer as Time;
                }
                self.record_encounter_if_needed(now, from);
            }

            // Keepalive ACK while already Established
            (NeighborPhase::Established, HelloFlag::Ack) => {
                let n = self.neighbor_mut(from);
                n.last_contact = now;
                n.peer_timer = timer as Time;
            }

            // Out-of-sync ACK while Down -> force peer reset with RSTACK
            (NeighborPhase::Down, HelloFlag::Ack) => {
                let rst = ProphetPacket::Hello {
                    from: self.id.clone(),
                    version,
                    flag: HelloFlag::RstAck,
                    timer: timer_units,
                };
                out.push(Transmission::new(now + 1, rst));
            }

            // Peer requested reset -> tear down session
            (_, HelloFlag::RstAck) => {
                self.neighbor_mut(from).reset();
            }

            // Late SYNACK while already Established -> refresh keepalive
            (NeighborPhase::Established, HelloFlag::SynAck) => {
                self.neighbor_mut(from).last_contact = now;
            }
        }
    }

    fn drive_hellos(
        &mut self,
        now: Time,
        visible_neighbors: &HashSet<NodeId>,
        out: &mut Vec<Transmission<ProphetPacket>>,
    ) {
        let hello_interval = self.cfg.hello_interval;
        let timer_units = (hello_interval.min(255)) as u8;
        let self_id = self.id.clone();

        for peer in visible_neighbors {
            let n = self.neighbor_mut(peer);
            if let Some(last) = n.last_hello {
                if now.saturating_sub(last) < hello_interval {
                    continue;
                }
            }
            n.last_hello = Some(now);

            let flag = match n.phase {
                NeighborPhase::Down | NeighborPhase::SynSent => {
                    n.phase = NeighborPhase::SynSent;
                    HelloFlag::Syn
                }
                NeighborPhase::SynRcvd => HelloFlag::SynAck,
                NeighborPhase::Established => HelloFlag::Ack,
            };

            n.last_hello = Some(now);
            let pkt = ProphetPacket::Hello {
                from: self_id.clone(),
                version: 2,
                flag,
                timer: timer_units,
            };
            out.push(Transmission::new(now + 1, pkt));
        }
    }
    fn is_established(&self, peer: &NodeId) -> bool {
        self.neighbors
            .get(peer)
            .map(|n| n.phase == NeighborPhase::Established)
            .unwrap_or(false)
    }
}
impl Prophet {
    /// Enqueues a bundle, evicting an existing bundle if buffer capacity is reached.
    fn enqueue_bundle(&mut self, now: Time, bundle: Bundle) {
        if self.bundles.contains_key(&bundle.id) {
            return;
        }
        if let Some(cap) = self.cfg.max_buffer_bundles {
            while self.bundles.len() >= cap {
                if evict_one(
                    &mut self.bundles,
                    &self.preds,
                    &self.id,
                    now,
                    self.cfg.queue_policy,
                )
                .is_none()
                {
                    break;
                }
            }
        }
        self.bundles.insert(bundle.id, bundle);
    }

    pub fn create_bundle(&mut self, now: Time, dst: NodeId, size_bytes: usize) -> Bundle {
        let id = BundleId(self.next_bundle_id);
        self.next_bundle_id += 1;
        let b = Bundle {
            id,
            src: self.id.clone(),
            dst,
            created_at: now,
            ttl: self.cfg.default_ttl,
            size_bytes,
            forward_count: 0,
            p_max: 0.0,
            fp: 0.0,
        };
        self.enqueue_bundle(now, b.clone());
        b
    }

    /// Drives RFC 6693 Section 4.3 Information Exchange (RIB + Bundle Passing).
    /// Drives RFC 6693 Section 4.3 Information Exchange (RIB + Bundle Passing).
    fn drive_information_exchange(
        &mut self,
        now: Time,
        visible_neighbors: &HashSet<NodeId>,
        out: &mut Vec<Transmission<ProphetPacket>>,
    ) {
        // Lazily computed once per tick if at least one peer needs a RIB update
        let mut cached_rib: Option<(Vec<NodeId>, Vec<(u16, f64)>)> = None;

        for peer in visible_neighbors {
            let (phase, next_rib, rib_received, peer_rib, pending_offers, accepted_bundles) = {
                let n = match self.neighbors.get(peer) {
                    Some(state) => state,
                    None => continue,
                };
                (
                    n.phase,
                    n.next_rib,
                    n.rib_received,
                    n.rib.clone(),
                    n.pending_offers.clone(),
                    n.accepted_bundles.clone(),
                )
            };

            if phase != NeighborPhase::Established {
                continue;
            }

            // Sub-phase 1: Per-neighbor RIB Exchange
            if now >= next_rib {
                let (dict, entries) = cached_rib.get_or_insert_with(|| {
                    self.age_and_prune(now);
                    self.build_rib_dict_and_entries()
                });

                out.push(Transmission::new(
                    now + 1,
                    ProphetPacket::RibDict {
                        from: self.id.clone(),
                        dict: dict.clone(),
                    },
                ));
                out.push(Transmission::new(
                    now + 2,
                    ProphetPacket::Rib {
                        from: self.id.clone(),
                        entries: entries.clone(),
                    },
                ));

                if let Some(n) = self.neighbors.get_mut(peer) {
                    n.next_rib = now + self.cfg.rib_interval;
                }
            }

            // Sub-phase 2: Bundle Passing (Offers & Data)
            if !rib_received {
                continue;
            }

            // Collect eligible bundles for BundleOffer
            let mut candidates: Vec<(&Bundle, f64, f64)> = Vec::new();
            for bundle in self.bundles.values() {
                if self.delivered.contains(&bundle.id)
                    || pending_offers.contains(&bundle.id)
                    || accepted_bundles.contains(&bundle.id)
                {
                    continue;
                }

                let my_p = get_pred(&self.preds, &self.id, &bundle.dst);
                let peer_p = peer_rib.get(&bundle.dst).copied().unwrap_or(0.0);
                let is_direct_dst = bundle.dst == *peer;

                if should_forward(
                    self.cfg.forwarding_strategy,
                    bundle,
                    my_p,
                    peer_p,
                    is_direct_dst,
                    self.cfg.nf_max,
                    self.cfg.p_thresh,
                ) {
                    candidates.push((bundle, my_p, peer_p));
                }
            }

            sort_candidates(self.cfg.forwarding_strategy, &mut candidates);

            let mut offers = Vec::new();
            for (bundle, _, _) in candidates {
                offers.push(BundleOfferEntry {
                    bundle_id: bundle.id,
                    src: bundle.src.clone(),
                    dst: bundle.dst.clone(),
                    created_at: bundle.created_at,
                    custody_requested: false,
                });
            }

            if !offers.is_empty() {
                if let Some(n) = self.neighbors.get_mut(peer) {
                    for o in &offers {
                        n.pending_offers.insert(o.bundle_id);
                    }
                }
                out.push(Transmission::new(
                    now + 1,
                    ProphetPacket::BundleOffer {
                        from: self.id.clone(),
                        offers,
                    },
                ));
            }

            // Transmit Data frames for bundles accepted by this peer
            for bid in accepted_bundles {
                if self.sent_this_tick.contains(&(peer.clone(), bid)) {
                    continue;
                }
                if let Some(bundle) = self.bundles.get(&bid) {
                    out.push(Transmission::new(
                        now + 2,
                        ProphetPacket::Data {
                            from: self.id.clone(),
                            bundle: bundle.clone(),
                        },
                    ));
                    self.sent_this_tick.insert((peer.clone(), bid));
                }
            }
        }
    }

    fn handle_rib(&mut self, now: Time, from: &NodeId, entries: &[(u16, f64)]) {
        self.age_and_prune(now);

        let peer_rib = {
            let n = self.neighbor_mut(from);
            n.last_contact = now;
            n.rib.clear();
            for (idx, p) in entries {
                if let Some(nid) = n.rib_dict.get(*idx as usize) {
                    n.rib.insert(nid.clone(), *p);
                }
            }
            n.rib_received = true;
            n.rib.clone()
        };
        update_transitive(
            &mut self.preds,
            from,
            &peer_rib,
            self.cfg.beta,
            self.cfg.p_min,
            &self.id,
        );
    }

    fn handle_bundle_offer(
        &mut self,
        now: Time,
        from: &NodeId,
        offers: &[BundleOfferEntry],
    ) -> Vec<BundleResponseEntry> {
        self.neighbor_mut(from).last_contact = now;

        let mut responses = Vec::new();
        for offer in offers {
            let already_have = self.delivered.contains(&offer.bundle_id)
                || self.bundles.contains_key(&offer.bundle_id);

            responses.push(BundleResponseEntry {
                bundle_id: offer.bundle_id,
                accepted: !already_have,
            });
        }
        responses
    }

    fn handle_bundle_response(
        &mut self,
        now: Time,
        from: &NodeId,
        responses: &[BundleResponseEntry],
    ) {
        let n = self.neighbor_mut(from);
        n.last_contact = now;

        for resp in responses {
            n.pending_offers.remove(&resp.bundle_id);
            if resp.accepted {
                n.accepted_bundles.insert(resp.bundle_id);
            }
        }
    }

    fn handle_data(&mut self, now: Time, from: &NodeId, bundle: &Bundle) -> bool {
        self.neighbor_mut(from).last_contact = now;

        if self.delivered.contains(&bundle.id) {
            return true;
        }

        if bundle.dst == self.id {
            self.delivered.insert(bundle.id);
            self.bundles.remove(&bundle.id);
            return true;
        }

        self.enqueue_bundle(now, bundle.clone());
        true
    }
}
