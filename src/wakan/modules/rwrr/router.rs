//! Main dual-radio state machine ([`RwrrRouter`]) for Rendezvous with Rama Routing (`RwRR`).
//!
//! Coordinates:
//! - **Control Plane (LoRa):** Emits minimal `"I'm still here"` [`Heartbeat`](RwrrControlPacket::Heartbeat)
//!   pings, broadcasts one-time [`ConfluGreeting`](RwrrControlPacket::ConfluGreeting) state
//!   exchanges on neighbor arrival (eavesdropped by all co-present peers to track live
//!   `Rama Drove` capacity), runs Bundle-level trajectory auctions across top upcoming
//!   `Conflu`s, partitions winning `Rama Converge` coalitions into disjoint `Bundolphin`
//!   slices, and handles targeted `Rama Depot` [`PickupRequest`](RwrrControlPacket::PickupRequest) pulls.
//! - **Data Plane (`Rama Incident` / Wi-Fi):** Stays asleep until an armed rendezvous reaches
//!   its agreed `handoff_conflu`, then executes 3-phase `Spaghettification` transfers
//!   ([`PodManifest`](RwrrMulePacket::PodManifest) -> [`BundolphinData`](RwrrMulePacket::BundolphinData) ->
//!   [`PodDespawnAck`](RwrrMulePacket::PodDespawnAck)).

use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
};

use crate::wakan::modules::{
    frac_min_hash::{FracMinHashId, PrecisionTier, TruncatedFmhId},
    rwrr::{
        coalition::{
            partition_rama_converge_coalition, CustodyStore, IncomingPodReplica, LegMemory,
            OutgoingPod,
        },
        config::RwrrConfig,
        packets::{
            BundleKind, Bundolphin, ConfluKey, PheromoneHop, PheromoneTrail, RwrrControlPacket,
            RwrrMulePacket, TrajectoryBid,
        },
        topology::{ConfluGraph, ConfluSession, LeaveOutcome, MeetingCounts, SettleOutcome},
    },
};
use crate::wakan_sim::{NodeId, Time, Transmission};
/// Opportunistic dual-radio router implementing Rendezvous with Rama Routing (`RwRR`).
#[derive(Debug, Clone)]
pub struct RwrrRouter {
    /// Simulator-level node identifier.
    id: NodeId,
    /// 64-bit numeric node identifier.
    id_u64: u64,
    /// Protocol, radio timing, and buffer parameters.
    cfg: RwrrConfig,

    // --- Topological Map & Capacity Memory ---
    session: ConfluSession,
    last_finalized_conflu: Option<FracMinHashId>,
    conflu_trail: Vec<FracMinHashId>,
    active_peer_free_bytes: HashMap<u64, usize>,
    meetings: MeetingCounts,
    graph: ConfluGraph,

    // --- Active Neighborhood Liveness ---
    active_peers: HashMap<u64, Time>,
    peer_node_ids: HashMap<u64, NodeId>,

    // --- Bundolphin Custody, Coalition Auctions & Spaghettification Pods ---
    custody: CustodyStore,
    leg_memory: LegMemory,
    collected_bids: HashMap<u64, Vec<TrajectoryBid>>,
    announced_this_epoch: HashSet<u64>,
    /// Bundles intentionally parked in a `Rama Depot` waiting for a `PickupRequest`.
    parked_depot_bundles: HashSet<u64>,
    /// Outgoing `Spaghettification` pods keyed by `(peer_u64, bundle_id)`.
    outgoing_pods: HashMap<(u64, u64), OutgoingPod>,
    /// Incoming `Spaghettification` replica manifests keyed by `(from_u64, bundle_id)`.
    incoming_replicas: HashMap<(u64, u64), IncomingPodReplica>,

    // --- Periodic Timers ---
    next_heartbeat: Time,
    next_evaporate: Time,

    pending_claims: HashMap<u64, HashSet<u64>>,
}

impl RwrrRouter {
    /// Maximum number of top upcoming `Conflu` meeting points advertised in `BundleAnnounce`.
    const MAX_HANDOFF_CANDIDATES: usize = 4;

    /// Creates a new [`RwrrRouter`] for node `(id, id_u64)` using `cfg`.
    pub fn new(id: NodeId, id_u64: u64, cfg: RwrrConfig) -> Self {
        Self {
            id,
            id_u64,
            session: ConfluSession::new(id_u64, cfg.heartbeat_interval, cfg.departure_threshold),
            last_finalized_conflu: None,
            conflu_trail: Vec::new(),
            active_peer_free_bytes: HashMap::new(),
            meetings: MeetingCounts::new(cfg.ticket_budget as usize, cfg.match_threshold),
            graph: ConfluGraph::new(cfg.match_threshold, cfg.max_capacity_entries),
            active_peers: HashMap::new(),
            peer_node_ids: HashMap::new(),
            custody: CustodyStore::new(),
            leg_memory: LegMemory::new(),
            collected_bids: HashMap::new(),
            announced_this_epoch: HashSet::new(),
            parked_depot_bundles: HashSet::new(),
            outgoing_pods: HashMap::new(),
            incoming_replicas: HashMap::new(),
            next_heartbeat: 0,
            next_evaporate: cfg.evaporate_interval,
            pending_claims: HashMap::new(),
            cfg,
        }
    }

    /// Originates a new logical bundle destined for `dst` (`total_size_bytes`), slicing it
    /// into atomic [`Bundolphin`] units stored in local custody.
    ///
    /// Returns `(bundle_id, bundolphins)`.
    pub fn create_bundle(
        &mut self,
        now: Time,
        dst: u64,
        total_size_bytes: usize,
    ) -> (u64, Vec<Bundolphin>) {
        self.custody
            .originate_bundle(now, self.id_u64, dst, total_size_bytes, &self.cfg)
    }

    /// Parks a heavy `Data` bundle locally at this node as a `Rama Depot` (suppressing routine
    /// whole-bundle auctions) and spawns a lightweight 24-byte `ClaimStub` routed toward the
    /// destination's likely `Conflu`s so the destination can pull the heavy payload directly.
    pub fn park_in_depot_and_emit_stub(
        &mut self,
        now: Time,
        heavy_bundle_id: u64,
    ) -> Option<Bundolphin> {
        let stub = self
            .custody
            .emit_claim_stub(now, self.id_u64, heavy_bundle_id)?;
        self.parked_depot_bundles.insert(heavy_bundle_id);
        Some(stub)
    }

    /// Total payload bytes currently held in custody across all `Bundolphin`s.
    pub fn used_buffer_bytes(&self) -> usize {
        self.custody.used_bytes()
    }

    /// Remaining free buffer bytes available on this node.
    pub fn free_buffer_bytes(&self) -> usize {
        self.custody.free_bytes(self.cfg.max_buffer_bytes)
    }

    /// Returns `true` if `bundle_id` has been completely reassembled and delivered to this node.
    pub fn is_delivered(&self, bundle_id: u64) -> bool {
        self.custody.is_delivered(bundle_id)
    }

    /// Returns `true` if the Wi-Fi radio currently has at least one awake `Rama Incident`
    /// pod window (either an outgoing pod whose `handoff_conflu` has been reached or an
    /// active incoming replica manifest).
    pub fn is_wifi_awake(&self) -> bool {
        self.outgoing_pods.values().any(|p| self.is_pod_awake(p))
            || self
                .incoming_replicas
                .values()
                .any(|r| self.is_replica_awake(r))
    }
    fn is_replica_awake(&self, rep: &IncomingPodReplica) -> bool {
        match rep.handoff_conflu {
            None => self.active_peers.contains_key(&rep.from_u64),
            Some(target_y) => {
                if !self.active_peers.contains_key(&rep.from_u64) {
                    return false;
                }
                let Some(curr) = self.current_active_conflu() else {
                    return false;
                };
                let curr_q = TruncatedFmhId::from_sketch(&curr, PrecisionTier::Bits64);
                curr_q.symmetric_containment(&target_y) >= self.cfg.match_threshold
            }
        }
    }
    /// Evaluates whether an [`OutgoingPod`] is ready to wake Wi-Fi right now.
    fn is_pod_awake(&self, pod: &OutgoingPod) -> bool {
        if !pod.ack_received {
            return false;
        }
        match pod.handoff_conflu {
            None => self.active_peers.contains_key(&pod.peer_u64),
            Some(target_y) => {
                if !self.active_peers.contains_key(&pod.peer_u64) {
                    return false;
                }
                let Some(curr) = self.current_active_conflu() else {
                    return false;
                };
                let curr_q = TruncatedFmhId::from_sketch(&curr, PrecisionTier::Bits64);
                curr_q.symmetric_containment(&target_y) >= self.cfg.match_threshold
            }
        }
    }

    /// Advances the router by one simulation tick.
    pub fn tick(
        &mut self,
        now: Time,
        incoming_control: Vec<RwrrControlPacket>,
        incoming_mule: Vec<RwrrMulePacket>,
        visible_lora_peers: &HashSet<NodeId>,
    ) -> (
        Vec<Transmission<RwrrControlPacket>>,
        Vec<Transmission<RwrrMulePacket>>,
    ) {
        let mut ctrl_out = Vec::new();
        let mut mule_out = Vec::new();

        // 1. Evict expired Bundolphins, rendezvous pods, incoming replicas, and leg records
        self.custody.evict_expired(now);
        self.outgoing_pods.retain(|_, p| now <= p.expires_at);
        self.incoming_replicas.retain(|_, r| now <= r.expires_at);
        self.leg_memory.retain_active(now);

        // 2. Process incoming Control Plane and Mule Plane packets
        for pkt in incoming_control {
            self.handle_control_packet(now, pkt, &mut ctrl_out);
        }
        for pkt in incoming_mule {
            self.handle_mule_packet(now, pkt, &mut ctrl_out, &mut mule_out);
        }

        // 3. Advance ConfluSession adaptive arrival window before evaluating departures
        if let SettleOutcome::EnteredNewConflu(transit_id) = self.session.tick(now) {
            self.finalize_conflu_epoch(transit_id, now);
        }

        // 4. Detect disconnected neighbors (timed out or no longer visible)
        let timeout = self.cfg.link_timeout;
        let disconnected: Vec<u64> = self
            .active_peers
            .iter()
            .filter_map(|(&peer_u64, &last_seen)| {
                let still_visible = self
                    .peer_node_ids
                    .get(&peer_u64)
                    .map(|nid| visible_lora_peers.contains(nid))
                    .unwrap_or(false);
                if !still_visible || now.saturating_sub(last_seen) > timeout {
                    Some(peer_u64)
                } else {
                    None
                }
            })
            .collect();

        for peer_u64 in disconnected {
            self.handle_peer_leave(peer_u64, now);
            self.active_peers.remove(&peer_u64);
            self.active_peer_free_bytes.remove(&peer_u64);
            // Spaghettification: if Wi-Fi drops mid-pod, keep unacked Bundolphins in custody
            self.outgoing_pods.retain(|&(p, _), _| p != peer_u64);
            self.incoming_replicas.retain(|&(p, _), _| p != peer_u64);
        }

        // 4b. Periodically evaporate stale pheromone edges in ConfluGraph
        if now >= self.next_evaporate {
            self.meetings
                .decay_stale(now.saturating_sub(self.cfg.evaporate_interval));
            self.graph
                .evaporate(self.cfg.graph_decay_factor, self.cfg.min_edge_weight);
            self.next_evaporate = now + self.cfg.evaporate_interval;
        }

        // 5. Emit minimal keep-alive Heartbeat
        if now >= self.next_heartbeat {
            let hb = RwrrControlPacket::Heartbeat {
                from: self.id.clone(),
                from_u64: self.id_u64,
            };
            ctrl_out.push(Transmission::new(now + 1, hb));
            self.next_heartbeat = now + self.cfg.heartbeat_interval;
        }

        // 6. Drive Bundle-level trajectory auctions & Rama Converge coalition slicing
        self.drive_coalition_auctions(now, &mut ctrl_out);

        // 7. Drive 3-phase Spaghettification transfers over Wi-Fi for awake pods
        self.drive_spaghettification_transfers(now, &mut mule_out);

        (ctrl_out, mule_out)
    }

    /// Updates neighbor liveness from any overheard control frame, broadcasting a one-time
    /// [`RwrrControlPacket::ConfluGreeting`] when a new peer joins the neighborhood and
    /// triggering a targeted [`RwrrControlPacket::PickupRequest`] if this node holds an
    /// unredeemed `ClaimStub` stored at `from_u64`.
    fn observe_control_peer(
        &mut self,
        now: Time,
        from: NodeId,
        from_u64: u64,
        ctrl_out: &mut Vec<Transmission<RwrrControlPacket>>,
    ) {
        self.peer_node_ids.insert(from_u64, from);
        let is_new = !self.active_peers.contains_key(&from_u64);
        self.active_peers.insert(from_u64, now);

        if is_new {
            self.session.peer_join(now, from_u64);
            self.announced_this_epoch.clear();
            self.collected_bids.clear();

            let greeting = RwrrControlPacket::ConfluGreeting {
                from: self.id.clone(),
                from_u64: self.id_u64,
                trail: self.build_outgoing_trail(),
                free_buffer_bytes: self.free_buffer_bytes(),
            };
            ctrl_out.push(Transmission::new(now + 1, greeting));

            // If we hold an unredeemed ClaimStub pointing to `from_u64`, request pickup now
            if let Some(claim_ids) = self.pending_claims.get(&from_u64).cloned() {
                let pickup_conflus = self.candidate_handoff_conflus();
                for orig_id in claim_ids {
                    if self.custody.is_delivered(orig_id) {
                        continue;
                    }
                    ctrl_out.push(Transmission::new(
                        now + 1,
                        RwrrControlPacket::PickupRequest {
                            from: self.id.clone(),
                            from_u64: self.id_u64,
                            to_depot: from_u64,
                            bundle_id: orig_id,
                            pickup_conflus: pickup_conflus.clone(),
                        },
                    ));
                }
            }
        }
    }

    /// Collects the carrier's top upcoming `Conflu` meeting points `(Y_i, p_carrier(Y_i))`
    /// ordered by cycle-presence weight descending, bounded to `MAX_HANDOFF_CANDIDATES`.
    fn candidate_handoff_conflus(&self) -> Vec<(TruncatedFmhId, f64)> {
        let mut out = Vec::new();
        if let Some(curr) = self.current_active_conflu() {
            out.push((
                TruncatedFmhId::from_sketch(&curr, PrecisionTier::Bits64),
                1.0,
            ));
        }

        let mut historical = self
            .meetings
            .candidate_conflus_for_peer(self.id_u64, self.cfg.min_cycle_visits);
        historical.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal));

        for (hist_key, weight) in historical {
            if out.len() >= Self::MAX_HANDOFF_CANDIDATES {
                break;
            }
            let already_listed = out.iter().any(|(existing, _)| {
                existing.symmetric_containment(&hist_key) >= self.cfg.match_threshold
            });
            if !already_listed {
                out.push((hist_key, weight));
            }
        }
        out
    }

    fn handle_peer_leave(&mut self, peer_u64: u64, now: Time) {
        match self.session.peer_leave(peer_u64) {
            LeaveOutcome::PeerDeparted => {}
            LeaveOutcome::SelfDeparted(conflu_id) | LeaveOutcome::SessionEnded(conflu_id) => {
                self.finalize_conflu_epoch(conflu_id, now);
            }
        }
    }

    fn finalize_conflu_epoch(&mut self, conflu_id: FracMinHashId, now: Time) {
        if let Some(ref prev) = self.last_finalized_conflu {
            self.graph.record_transition(prev, &conflu_id, 0.5);
        }

        // Evolve canonical vertex key via 4-bit decayed_union drift tracking
        let conflu_key = self
            .graph
            .observe_and_resolve_sketch(&conflu_id, &mut self.meetings);

        self.last_finalized_conflu = Some(conflu_id.clone());
        self.conflu_trail.push(conflu_id.clone());
        if self.conflu_trail.len() > 16 {
            self.conflu_trail.remove(0);
        }

        // Sum free buffer capacity across self + all eavesdropped peers in this Conflu epoch
        let mut total_free_bytes = self.free_buffer_bytes();
        for (_, peer_free) in self.active_peer_free_bytes.drain() {
            total_free_bytes = total_free_bytes.saturating_add(peer_free);
        }
        self.graph
            .capacities
            .record_conflu_capacity(&conflu_key, total_free_bytes);

        let mut all_epoch_peers: HashSet<u64> = self.active_peers.keys().copied().collect();
        all_epoch_peers.insert(self.id_u64);
        for peer in all_epoch_peers {
            self.meetings.record_meeting(now, peer, &conflu_id);
        }

        self.announced_this_epoch.clear();
        self.collected_bids.clear();
    }

    fn current_active_conflu(&self) -> Option<FracMinHashId> {
        if !self.active_peers.is_empty() {
            let members = std::iter::once(self.id_u64).chain(self.active_peers.keys().copied());
            FracMinHashId::from_nodes(members)
        } else {
            None
        }
    }

    fn current_or_last_conflu(&self) -> Option<FracMinHashId> {
        self.current_active_conflu()
            .or_else(|| self.last_finalized_conflu.clone())
    }

    fn build_outgoing_trail(&self) -> PheromoneTrail {
        let mut hops = Vec::with_capacity(self.conflu_trail.len() + 1);
        for (idx, sketch) in self.conflu_trail.iter().enumerate() {
            let likelihood = if idx == 0 {
                1.0
            } else {
                self.graph
                    .edge_weight(&self.conflu_trail[idx - 1], sketch)
                    .unwrap_or(0.5)
            };
            hops.push(PheromoneHop {
                conflu: TruncatedFmhId::from_sketch(sketch, PrecisionTier::Bits64),
                likelihood,
            });
        }

        // Append the node's live active Conflu at the tail if distinct from the last finalized hop
        if let Some(curr) = self.current_active_conflu() {
            let curr_q = TruncatedFmhId::from_sketch(&curr, PrecisionTier::Bits64);
            let already_tail = hops.last().is_some_and(|h| {
                h.conflu.symmetric_containment(&curr_q) >= self.cfg.match_threshold
            });
            if !already_tail {
                let likelihood = self
                    .conflu_trail
                    .last()
                    .and_then(|prev| self.graph.edge_weight(prev, &curr))
                    .unwrap_or(0.5);
                hops.push(PheromoneHop {
                    conflu: curr_q,
                    likelihood,
                });
            }
        }

        PheromoneTrail::new(hops).truncate_by_hop_distance()
    }

    fn handle_control_packet(
        &mut self,
        now: Time,
        pkt: RwrrControlPacket,
        ctrl_out: &mut Vec<Transmission<RwrrControlPacket>>,
    ) {
        match pkt {
            RwrrControlPacket::Heartbeat { from, from_u64 } => {
                if from_u64 == self.id_u64 {
                    return;
                }
                self.observe_control_peer(now, from, from_u64, ctrl_out);
            }

            RwrrControlPacket::ConfluGreeting {
                from,
                from_u64,
                trail,
                free_buffer_bytes,
            } => {
                if from_u64 == self.id_u64 {
                    return;
                }
                let ingested = if let Some(anchor_conflu) = self.current_or_last_conflu() {
                    self.graph.ingest_pheromone(&anchor_conflu, &trail)
                } else {
                    0
                };
                println!(
                    "[t={now} node={}] recv ConfluGreeting from={from_u64}: trail_len={}, ingested_edges={ingested}, all_keys={}",
                    self.id_u64,
                    trail.hops.len(),
                    self.graph.all_keys().len()
                );

                self.observe_control_peer(now, from, from_u64, ctrl_out);

                // Eavesdrop on every broadcast greeting to refresh this neighbor's free capacity
                self.active_peer_free_bytes
                    .insert(from_u64, free_buffer_bytes);

                if let Some(anchor_conflu) = self.current_or_last_conflu() {
                    self.graph.ingest_pheromone(&anchor_conflu, &trail);
                }
            }

            RwrrControlPacket::BundleAnnounce {
                from,
                from_u64,
                bundle_id,
                dst,
                held_bundolphins,
                bundolphin_bytes,
                holder_score,
                handoff_conflus,
            } => {
                if from_u64 == self.id_u64 || self.custody.is_delivered(bundle_id) {
                    return;
                }
                self.observe_control_peer(now, from, from_u64, ctrl_out);

                let cap_slots = self
                    .custody
                    .capacity_slots(bundolphin_bytes, self.cfg.max_buffer_bytes)
                    .min(held_bundolphins);
                if cap_slots == 0 {
                    return;
                }

                let admitted_bytes = (cap_slots as usize) * bundolphin_bytes;
                let accept_prob = self
                    .custody
                    .acceptance_factor(admitted_bytes, self.cfg.max_buffer_bytes);
                if accept_prob <= 0.0 {
                    return;
                }

                let active_conflu = self.current_active_conflu();
                let total_announced_bytes = (held_bundolphins as usize) * bundolphin_bytes;

                let mut bid = self.graph.evaluate_trajectory_bid(
                    self.id_u64,
                    active_conflu.as_ref(),
                    &handoff_conflus,
                    dst,
                    total_announced_bytes,
                    cap_slots,
                    &self.meetings,
                    &self.cfg,
                );
                println!(
                    "[t={now} node={}] BundleAnnounce eval: from={from_u64}, bid={bundle_id}, dst={dst}, cap_slots={cap_slots}, score={:.4}, holder_score={holder_score:.4}, handoff={:?}, target={:?}",
                    self.id_u64,
                    bid.score,
                    bid.handoff_conflu,
                    bid.target_conflu
                );

                if let Some(target_c) = bid.target_conflu {
                    if self.leg_memory.contains(bundle_id, &target_c) {
                        return;
                    }
                }

                bid.score *= accept_prob;

                if bid.score >= self.cfg.forge_threshold
                    && bid.score > holder_score + self.cfg.handoff_margin
                {
                    let reply = RwrrControlPacket::BidReply {
                        from: self.id.clone(),
                        from_u64: self.id_u64,
                        bundle_id,
                        bid,
                    };
                    ctrl_out.push(Transmission::new(now + 1, reply));
                }
            }

            RwrrControlPacket::BidReply {
                from,
                from_u64,
                bundle_id,
                bid,
            } => {
                if from_u64 == self.id_u64 {
                    return;
                }
                self.observe_control_peer(now, from, from_u64, ctrl_out);
                if self.custody.bundle_summary(bundle_id).is_some() {
                    self.collected_bids.entry(bundle_id).or_default().push(bid);
                }
            }

            RwrrControlPacket::ForgeRendezvous {
                from,
                from_u64,
                to_u64,
                bundle_id,
                handoff_conflu,
                target_conflu,
                assigned_seqs,
            } => {
                if from_u64 == self.id_u64 {
                    return;
                }
                self.observe_control_peer(now, from, from_u64, ctrl_out);
                if to_u64 != self.id_u64 || self.custody.is_delivered(bundle_id) {
                    return;
                }
                if let Some(target_c) = target_conflu {
                    if self.leg_memory.contains(bundle_id, &target_c) {
                        return;
                    }
                }

                // Arm incoming Spaghettification Replica Manifest for the assigned slice
                self.incoming_replicas.insert(
                    (from_u64, bundle_id),
                    IncomingPodReplica {
                        from_u64,
                        handoff_conflu,
                        expected_seqs: assigned_seqs.into_iter().collect(),
                        received_seqs: HashSet::new(),
                        expires_at: now + self.cfg.rendezvous_ttl,
                    },
                );

                let ack = RwrrControlPacket::ForgeAck {
                    from: self.id.clone(),
                    from_u64: self.id_u64,
                    to_u64: from_u64,
                    bundle_id,
                };
                ctrl_out.push(Transmission::new(now + 1, ack));
            }

            RwrrControlPacket::ForgeAck {
                from,
                from_u64,
                to_u64,
                bundle_id,
            } => {
                if from_u64 == self.id_u64 {
                    return;
                }
                self.observe_control_peer(now, from, from_u64, ctrl_out);
                if to_u64 != self.id_u64 {
                    return;
                }
                if let Some(pod) = self.outgoing_pods.get_mut(&(from_u64, bundle_id)) {
                    pod.ack_received = true;
                }
            }

            RwrrControlPacket::PickupRequest {
                from,
                from_u64,
                to_depot,
                bundle_id,
                pickup_conflus,
            } => {
                if from_u64 == self.id_u64 {
                    return;
                }
                self.observe_control_peer(now, from, from_u64, ctrl_out);
                if to_depot != self.id_u64 {
                    return;
                }
                let Some((_, seqs, _)) = self.custody.bundle_summary(bundle_id) else {
                    return;
                };

                // Unpark the heavy bundle and forge a direct or Conflu-intersecting pickup
                self.parked_depot_bundles.remove(&bundle_id);

                let handoff_conflu = if self.active_peers.contains_key(&from_u64) {
                    None
                } else {
                    let my_conflus = self.candidate_handoff_conflus();
                    pickup_conflus
                        .iter()
                        .filter_map(|&(dst_y, dst_p)| {
                            let my_p = my_conflus
                                .iter()
                                .map(|(my_y, p)| p * my_y.symmetric_containment(&dst_y))
                                .fold(0.0_f64, f64::max);
                            (my_p > 0.0).then_some((dst_y, dst_p * my_p))
                        })
                        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
                        .map(|(y, _)| y)
                };

                self.forge_pod_rendezvous(
                    now,
                    from_u64,
                    bundle_id,
                    handoff_conflu,
                    None,
                    seqs,
                    ctrl_out,
                );
            }

            RwrrControlPacket::DeliveryReceipt {
                from,
                from_u64,
                bundle_id,
            } => {
                if from_u64 != self.id_u64 {
                    self.observe_control_peer(now, from, from_u64, ctrl_out);
                }
                self.custody.mark_delivered_and_purge(bundle_id);
                self.parked_depot_bundles.remove(&bundle_id);
                self.outgoing_pods.retain(|&(_, bid), _| bid != bundle_id);
                self.incoming_replicas
                    .retain(|&(_, bid), _| bid != bundle_id);
                self.collected_bids.remove(&bundle_id);
            }
        }
    }

    fn handle_mule_packet(
        &mut self,
        now: Time,
        pkt: RwrrMulePacket,
        ctrl_out: &mut Vec<Transmission<RwrrControlPacket>>,
        mule_out: &mut Vec<Transmission<RwrrMulePacket>>,
    ) {
        match pkt {
            RwrrMulePacket::PodManifest {
                from_u64,
                to_u64,
                bundle_id,
                expected_seqs,
                ..
            } => {
                if to_u64 != self.id_u64 {
                    return;
                }
                let replica = self
                    .incoming_replicas
                    .entry((from_u64, bundle_id))
                    .or_insert_with(|| IncomingPodReplica {
                        from_u64,
                        handoff_conflu: None,
                        expected_seqs: HashSet::new(),
                        received_seqs: HashSet::new(),
                        expires_at: now + self.cfg.rendezvous_ttl,
                    });
                replica.expected_seqs.extend(expected_seqs);
                replica.expires_at = now + self.cfg.rendezvous_ttl;
            }

            RwrrMulePacket::BundolphinData {
                from_u64,
                to_u64,
                bundolphin,
                ..
            } => {
                if to_u64 != self.id_u64 {
                    return;
                }
                let bundle_id = bundolphin.bundle_id;
                let seq_idx = bundolphin.seq_idx;
                let kind = bundolphin.kind;

                match self.custody.receive_bundolphin(
                    self.id_u64,
                    bundolphin,
                    self.cfg.max_buffer_bytes,
                ) {
                    Ok(completed_at_dst) => {
                        if let Some(replica) =
                            self.incoming_replicas.get_mut(&(from_u64, bundle_id))
                        {
                            replica.received_seqs.insert(seq_idx);
                        }

                        // Emit Phase 3 PodDespawnAck for the confirmed pearl(s)
                        let ack_seqs = self
                            .incoming_replicas
                            .get(&(from_u64, bundle_id))
                            .map(|r| r.received_seqs.iter().copied().collect())
                            .unwrap_or_else(|| vec![seq_idx]);

                        let is_pod_complete = self
                            .incoming_replicas
                            .get(&(from_u64, bundle_id))
                            .is_some_and(|r| {
                                !r.expected_seqs.is_empty()
                                    && r.expected_seqs.is_subset(&r.received_seqs)
                            });

                        if is_pod_complete {
                            self.incoming_replicas.remove(&(from_u64, bundle_id));
                        }

                        mule_out.push(Transmission::new(
                            now + 1,
                            RwrrMulePacket::PodDespawnAck {
                                from: self.id.clone(),
                                from_u64: self.id_u64,
                                to_u64: from_u64,
                                bundle_id,
                                received_seqs: ack_seqs,
                            },
                        ));

                        if completed_at_dst {
                            // Clear any pending ClaimStub entry now that the payload has arrived
                            self.pending_claims.retain(|_, ids| {
                                ids.remove(&bundle_id);
                                !ids.is_empty()
                            });

                            ctrl_out.push(Transmission::new(
                                now + 1,
                                RwrrControlPacket::DeliveryReceipt {
                                    from: self.id.clone(),
                                    from_u64: self.id_u64,
                                    bundle_id,
                                },
                            ));

                            // If a ClaimStub just completed, record it in `pending_claims` so we
                            // pull the payload whenever `depot_node` is in range, and fire an
                            // immediate PickupRequest if `depot_node` is already reachable
                            if let BundleKind::ClaimStub {
                                original_bundle_id,
                                depot_node,
                            } = kind
                            {
                                self.pending_claims
                                    .entry(depot_node)
                                    .or_default()
                                    .insert(original_bundle_id);

                                if self.active_peers.contains_key(&depot_node) {
                                    ctrl_out.push(Transmission::new(
                                        now + 1,
                                        RwrrControlPacket::PickupRequest {
                                            from: self.id.clone(),
                                            from_u64: self.id_u64,
                                            to_depot: depot_node,
                                            bundle_id: original_bundle_id,
                                            pickup_conflus: self.candidate_handoff_conflus(),
                                        },
                                    ));
                                }
                            }
                        }
                    }
                    Err(()) => {
                        // Buffer full: withhold PodDespawnAck so sender retains custody
                    }
                }
            }

            RwrrMulePacket::PodDespawnAck {
                from_u64,
                to_u64,
                bundle_id,
                received_seqs,
                ..
            } => {
                if to_u64 != self.id_u64 {
                    return;
                }
                // Selectively despawn only confirmed Bundolphin pearls
                self.custody.despawn_seqs(bundle_id, &received_seqs);

                let mut pod_done = false;
                let mut completed_target = None;
                if let Some(pod) = self.outgoing_pods.get_mut(&(from_u64, bundle_id)) {
                    let confirmed_set: HashSet<u16> = received_seqs.iter().copied().collect();
                    pod.pending_seqs.retain(|seq| !confirmed_set.contains(seq));
                    if pod.pending_seqs.is_empty() {
                        pod_done = true;
                        completed_target = pod.target_conflu;
                    }
                }

                if pod_done {
                    self.outgoing_pods.remove(&(from_u64, bundle_id));
                    self.collected_bids.remove(&bundle_id);
                    if let Some(target_c) = completed_target {
                        self.leg_memory
                            .record(bundle_id, target_c, now + self.cfg.leg_memory_ttl);
                    }
                }
            }
        }
    }

    /// Drives Bundle-level trajectory auctions and partitions winning `Rama Converge`
    /// coalitions into disjoint `Bundolphin` slices.
    fn drive_coalition_auctions(
        &mut self,
        now: Time,
        ctrl_out: &mut Vec<Transmission<RwrrControlPacket>>,
    ) {
        if self.active_peers.is_empty() {
            return;
        }

        let bundle_ids = self.custody.held_bundle_ids();
        let util = (self.used_buffer_bytes() as f64) / (self.cfg.max_buffer_bytes.max(1) as f64);

        for bid in bundle_ids {
            if self.custody.is_delivered(bid) || self.parked_depot_bundles.contains(&bid) {
                continue;
            }
            // Skip bundles already assigned to an active outgoing pod
            if self.outgoing_pods.keys().any(|&(_, b)| b == bid) {
                continue;
            }

            let Some((sample, held_seqs, total_bytes)) = self.custody.bundle_summary(bid) else {
                continue;
            };
            let dst = sample.dst;

            // 1. Direct delivery fast-path when destination is an active neighbor
            if self.active_peers.contains_key(&dst) {
                self.forge_pod_rendezvous(now, dst, bid, None, None, held_seqs, ctrl_out);
                continue;
            }

            // 2. Compute holder's own score (scaled by holder buffer headroom + Rama Depot offload)
            let active_conflu = self.current_or_last_conflu();
            let (mut holder_score, _) = self.graph.evaluate_self_score(
                self.id_u64,
                active_conflu.as_ref(),
                dst,
                total_bytes,
                &self.meetings,
                &self.cfg,
            );
            let holder_headroom = self.custody.acceptance_factor(0, self.cfg.max_buffer_bytes);
            holder_score *= holder_headroom;
            if util >= self.cfg.depot_offload_ratio {
                holder_score *= (1.0 - util).clamp(0.05, 1.0);
            }

            // 3. Broadcast Bundle-level trajectory auction once per epoch
            if !self.announced_this_epoch.contains(&bid) {
                self.announced_this_epoch.insert(bid);
                self.collected_bids.insert(bid, Vec::new());

                let ann = RwrrControlPacket::BundleAnnounce {
                    from: self.id.clone(),
                    from_u64: self.id_u64,
                    bundle_id: bid,
                    dst,
                    held_bundolphins: held_seqs.len() as u16,
                    bundolphin_bytes: sample.size_bytes,
                    holder_score,
                    handoff_conflus: self.candidate_handoff_conflus(),
                };
                ctrl_out.push(Transmission::new(now + 1, ann));
                continue;
            }

            // 4. Partition winning Rama Converge coalition across co-aligned bidders
            if let Some(bids) = self.collected_bids.get(&bid) {
                println!(
                    "[t={now} node={}] drive_coalition_auctions: bid={bid}, active_peers={:?}, collected_bids={bids:?}",
                    self.id_u64,
                    self.active_peers.keys().collect::<Vec<_>>()
                );
                let eligible_bids: Vec<TrajectoryBid> = bids
                    .iter()
                    .copied()
                    .filter(|b| {
                        b.target_conflu
                            .map_or(true, |tc| !self.leg_memory.contains(bid, &tc))
                    })
                    .collect();

                let slices = partition_rama_converge_coalition(
                    self.id_u64,
                    holder_score,
                    &held_seqs,
                    &eligible_bids,
                    &self.cfg,
                );

                for slice in slices {
                    self.custody
                        .set_target_conflu(bid, &slice.assigned_seqs, slice.target_conflu);
                    self.forge_pod_rendezvous(
                        now,
                        slice.peer_id,
                        bid,
                        slice.handoff_conflu,
                        slice.target_conflu,
                        slice.assigned_seqs,
                        ctrl_out,
                    );
                }
            }
        }
    }

    /// Executes Phase 1 (`PodManifest`) and Phase 2 (`BundolphinData` pearls) over Wi-Fi
    /// for all awake [`OutgoingPod`] windows.
    fn drive_spaghettification_transfers(
        &mut self,
        now: Time,
        mule_out: &mut Vec<Transmission<RwrrMulePacket>>,
    ) {
        let keys: Vec<(u64, u64)> = self.outgoing_pods.keys().copied().collect();

        for key in keys {
            let Some(pod) = self.outgoing_pods.get(&key) else {
                continue;
            };
            if !self.is_pod_awake(pod) {
                continue;
            }
            let peer_u64 = pod.peer_u64;
            let bundle_id = pod.bundle_id;
            let pending_seqs = pod.pending_seqs.clone();
            let needs_manifest = !pod.manifest_sent;

            // Phase 1: Replica Manifest
            if needs_manifest {
                if let Some(pod_mut) = self.outgoing_pods.get_mut(&key) {
                    pod_mut.manifest_sent = true;
                }
                mule_out.push(Transmission::new(
                    now + 1,
                    RwrrMulePacket::PodManifest {
                        from: self.id.clone(),
                        from_u64: self.id_u64,
                        to_u64: peer_u64,
                        bundle_id,
                        expected_seqs: pending_seqs.clone(),
                    },
                ));
            }

            // Phase 2: String of Pearls (individual Bundolphin packets)
            let pearls = self.custody.get_bundolphins(bundle_id, &pending_seqs);
            for bundolphin in pearls {
                mule_out.push(Transmission::new(
                    now + 1,
                    RwrrMulePacket::BundolphinData {
                        from: self.id.clone(),
                        from_u64: self.id_u64,
                        to_u64: peer_u64,
                        bundolphin,
                    },
                ));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn forge_pod_rendezvous(
        &mut self,
        now: Time,
        peer_u64: u64,
        bundle_id: u64,
        handoff_conflu: Option<ConfluKey>,
        target_conflu: Option<ConfluKey>,
        assigned_seqs: Vec<u16>,
        ctrl_out: &mut Vec<Transmission<RwrrControlPacket>>,
    ) {
        self.outgoing_pods.insert(
            (peer_u64, bundle_id),
            OutgoingPod {
                peer_u64,
                bundle_id,
                expires_at: now + self.cfg.rendezvous_ttl,
                ack_received: false,
                handoff_conflu,
                target_conflu,
                manifest_sent: false,
                pending_seqs: assigned_seqs.clone(),
            },
        );

        ctrl_out.push(Transmission::new(
            now + 1,
            RwrrControlPacket::ForgeRendezvous {
                from: self.id.clone(),
                from_u64: self.id_u64,
                to_u64: peer_u64,
                bundle_id,
                handoff_conflu,
                target_conflu,
                assigned_seqs,
            },
        ));
    }
}
