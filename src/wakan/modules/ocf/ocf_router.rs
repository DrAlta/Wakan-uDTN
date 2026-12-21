//! Opportunistic Contact Forging (OCF) dual-radio router backed by [`FracMinHashId`].
//!
//! Coordinates a low-power, long-range LoRa control plane with an on-demand, high-bandwidth
//! Wi-Fi data/mule plane:
//! - Discovers emergent `Conflu` gatherings and pub/sub `Clique` communities via
//!   [`ConfluSession`] and adaptive [`FracMinHashId`] set sketches.
//! - Propagates distance-truncated [`PheromoneTrail`] beacons to build a backward-chained
//!   [`ConfluGraph`] with bounded [`MeetingCounts`] encounter memory.
//! - Negotiates cooperative carrier bids (`BundleAnnounce` / `BidReply`) or proactive
//!   pub/sub gossip handoffs and wakes Wi-Fi strictly for confirmed `ForgeRendezvous` windows.

use std::collections::{HashMap, HashSet};

use qol::logy;

use crate::wakan::modules::conflu::{
    CarrierBid, CliqueState, ConfluGraph, ConfluKey, ConfluSession, LeaveOutcome, MeetingCounts,
    PheromoneHop, PheromoneTrail, RoutingTarget, SettleOutcome,
};
use crate::wakan::modules::frac_min_hash::{FracMinHashId, PrecisionTier, TruncatedFmhId};
use crate::wakan::modules::ocf::{
    BundleTarget, OcfBundle, OcfConfig, OcfControlPlanePacket, OcfMulePacket,
};
use crate::wakan_sim::{NodeId, Time, Transmission};

/// Tracks an active Wi-Fi contact window forged over the LoRa control plane.
#[derive(Debug, Clone)]
struct ForgedWindow {
    /// 64-bit identifier of the peer participating in this Wi-Fi rendezvous.
    peer_u64: u64,
    /// Simulation timestamp after which this rendezvous window expires.
    expires_at: Time,
    /// `true` once `ForgeAck` has been exchanged and the Wi-Fi radio is ready to transfer.
    wifi_ready: bool,
}

/// Opportunistic Contact Forging (OCF) dual-radio router.
///
/// Combines emergent `Conflu` / `Clique` set discovery ([`FracMinHashId`]) with dual-radio
/// scheduling: LoRa negotiates paths and forges contacts on demand, while Wi-Fi wakes
/// strictly to transfer negotiated bundles.
#[derive(Debug, Clone)]
pub struct OcfRouter {
    /// Simulator-level node identifier.
    id: NodeId,
    /// 64-bit numeric node identifier used in FracMinHash sketches and routing tables.
    id_u64: u64,
    /// Router protocol and radio timing configuration.
    cfg: OcfConfig,

    // Topological clustering & pub/sub communities
    session: ConfluSession,
    last_finalized_conflu: Option<FracMinHashId>,
    conflu_trail: Vec<FracMinHashId>,
    cliques: HashMap<u32, CliqueState>,
    active_topic_peers: HashMap<u32, HashSet<u64>>,
    local_subscriptions: HashSet<u32>,

    // Empirical encounter memory & backward-chained contact graph
    meetings: MeetingCounts,
    graph: ConfluGraph,

    // Active neighborhood tracking (`peer_u64 -> last_seen`)
    active_peers: HashMap<u64, Time>,
    peer_node_ids: HashMap<u64, NodeId>,

    // Bundle storage & delivery suppression
    bundles: HashMap<u64, OcfBundle>,
    delivered: HashSet<u64>,
    next_bundle_id: u64,
    relayed_bundles: HashSet<u64>,

    // Cooperative bidding & forged Wi-Fi rendezvous windows
    collected_bids: HashMap<u64, Vec<CarrierBid>>,
    announced_this_epoch: HashSet<u64>,
    forged_windows: HashMap<u64, ForgedWindow>,

    // Periodic timers
    next_beacon: Time,
    next_evaporate: Time,
}

impl OcfRouter {
    /// Creates a new [`OcfRouter`] for node `(id, id_u64)` using `cfg`.
    pub fn new(id: NodeId, id_u64: u64, cfg: OcfConfig) -> Self {
        Self {
            id,
            id_u64,
            session: ConfluSession::new(id_u64, cfg.beacon_interval, cfg.departure_threshold),
            last_finalized_conflu: None,
            conflu_trail: Vec::new(),
            cliques: HashMap::new(),
            active_topic_peers: HashMap::new(),
            local_subscriptions: HashSet::new(),
            meetings: MeetingCounts::new(cfg.ticket_budget, cfg.match_threshold, id_u64),
            graph: ConfluGraph::new(cfg.match_threshold),
            active_peers: HashMap::new(),
            peer_node_ids: HashMap::new(),
            bundles: HashMap::new(),
            delivered: HashSet::new(),
            next_bundle_id: 0,
            collected_bids: HashMap::new(),
            announced_this_epoch: HashSet::new(),
            forged_windows: HashMap::new(),
            next_beacon: 0,
            next_evaporate: cfg.evaporate_interval,
            relayed_bundles: HashSet::new(),
            cfg,
        }
    }

    /// Subscribes this node to a pub/sub `topic` so nearby peers update their [`CliqueState`].
    pub fn subscribe(&mut self, topic: u32) {
        self.local_subscriptions.insert(topic);
    }

    /// Creates and enqueues a new local bundle destined for a specific node or pub/sub topic.
    pub fn create_bundle(
        &mut self,
        now: Time,
        target: BundleTarget,
        size_bytes: usize,
    ) -> OcfBundle {
        let id = (self.id_u64 << 32) | (self.next_bundle_id & 0xFFFF_FFFF);
        self.next_bundle_id += 1;

        let initial_custodians = FracMinHashId::from_nodes([self.id_u64])
            .map(|s| TruncatedFmhId::from_sketch(&s, PrecisionTier::Bits64))
            .unwrap_or(TruncatedFmhId {
                tier: PrecisionTier::Bits64,
                len: 0,
                slots: [0; 4],
            });

        let bundle = OcfBundle {
            id,
            src: self.id_u64,
            target,
            created_at: now,
            ttl: self.cfg.default_ttl,
            size_bytes,
            target_conflu: None,
            visited_custodians: initial_custodians,
        };
        self.bundles.insert(id, bundle.clone());
        bundle
    }

    /// Returns `true` if the Wi-Fi radio currently has at least one active forged contact window.
    pub fn is_wifi_awake(&self) -> bool {
        !self.forged_windows.is_empty()
    }

    /// Advances the router by one simulation tick, processing incoming control/mule frames,
    /// updating [`ConfluSession`] and [`ConfluGraph`], emitting beacons, and driving Wi-Fi transfers.
    pub fn tick(
        &mut self,
        now: Time,
        incoming_control: Vec<OcfControlPlanePacket>,
        incoming_mule: Vec<OcfMulePacket>,
        visible_lora_peers: &HashSet<NodeId>,
    ) -> (
        Vec<Transmission<OcfControlPlanePacket>>,
        Vec<Transmission<OcfMulePacket>>,
    ) {
        let mut ctrl_out = Vec::new();
        let mut mule_out = Vec::new();

        // 1. Evict expired bundles and expired forged Wi-Fi rendezvous windows
        self.bundles
            .retain(|_, b| now.saturating_sub(b.created_at) < b.ttl);
        self.forged_windows.retain(|_, w| now <= w.expires_at);

        // 2. Process incoming Control Plane and Mule Plane packets
        for pkt in incoming_control {
            self.handle_control_packet(now, pkt, &mut ctrl_out);
        }
        for pkt in incoming_mule {
            self.handle_mule_packet(now, pkt, &mut ctrl_out, &mut mule_out);
        }

        // 3. Detect disconnected peers (timed out or no longer visible over LoRa)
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
            self.active_peers.remove(&peer_u64);
            self.handle_peer_leave(peer_u64);
        }

        // 4. Advance ConfluSession adaptive arrival window
        if let SettleOutcome::EnteredNewConflu(transit_id) = self.session.tick(now) {
            self.finalize_conflu_epoch(transit_id);
        }

        // 4b. Periodically evaporate stale pheromone edges in ConfluGraph
        if now >= self.next_evaporate {
            self.graph
                .evaporate(self.cfg.graph_decay_factor, self.cfg.min_edge_weight);
            self.next_evaporate = now + self.cfg.evaporate_interval;
        }

        // 5. Emit periodic Control Plane beacon
        if now >= self.next_beacon {
            let beacon = OcfControlPlanePacket::LoRaBeacon {
                from: self.id.clone(),
                from_u64: self.id_u64,
                subscribed_topics: self.local_subscriptions.iter().copied().collect(),
                trail: self.build_outgoing_trail(),
            };
            ctrl_out.push(Transmission::new(now + 1, beacon));
            self.next_beacon = now + self.cfg.beacon_interval;
        }

        // 6. Cooperative bundle announcements & contact forging over Control Plane
        self.drive_cooperative_forging(now, &mut ctrl_out);

        // 7. Transmit Mule Plane payloads strictly for confirmed forged windows
        self.drive_wifi_transfers(now, &mut mule_out);

        (ctrl_out, mule_out)
    }

    /// Checks whether the target node or a subscriber for the target topic is directly
    /// reachable among currently active neighbors.
    fn find_direct_recipient(&self, target: &BundleTarget) -> Option<u64> {
        match target {
            BundleTarget::Node(dst) => self.active_peers.contains_key(dst).then_some(*dst),
            BundleTarget::Topic(topic) => self.active_topic_peers.get(topic).and_then(|peers| {
                peers
                    .iter()
                    .find(|p| self.active_peers.contains_key(p))
                    .copied()
            }),
        }
    }

    /// Computes this node's cooperative [`CarrierBid`] score for delivering `target`.
    fn compute_bid_for_target(&mut self, target: &BundleTarget) -> CarrierBid {
        let active_conflu = self.current_or_last_conflu();
        match target {
            BundleTarget::Node(dst) => self.graph.evaluate_node_bid(
                self.id_u64,
                active_conflu.as_ref(),
                &RoutingTarget::Node(*dst),
                &self.meetings,
                &self.cfg.routing,
            ),
            BundleTarget::Topic(topic) => {
                if let Some(clique) = self.cliques.get(topic) {
                    self.graph.evaluate_node_bid(
                        self.id_u64,
                        active_conflu.as_ref(),
                        &RoutingTarget::Clique(clique),
                        &self.meetings,
                        &self.cfg.routing,
                    )
                } else {
                    CarrierBid {
                        peer_id: self.id_u64,
                        score: 0.0,
                        best_conflu: None,
                    }
                }
            }
        }
    }

    /// Forwards a peer departure to [`ConfluSession`] and finalizes the epoch if the local
    /// node departed or ended its session.
    fn handle_peer_leave(&mut self, peer_u64: u64) {
        match self.session.peer_leave(peer_u64) {
            LeaveOutcome::PeerDeparted => {}
            LeaveOutcome::SelfDeparted(conflu_id) | LeaveOutcome::SessionEnded(conflu_id) => {
                self.finalize_conflu_epoch(conflu_id);
            }
        }
    }

    /// Records a finalized `Conflu` transition into [`ConfluGraph`], updates [`MeetingCounts`],
    /// flushes observed topic subscribers into [`CliqueState`], and resets epoch bidding state.
    fn finalize_conflu_epoch(&mut self, conflu_id: FracMinHashId) {
        if let Some(ref prev) = self.last_finalized_conflu {
            self.graph.record_transition(prev, &conflu_id, 0.5);
        }
        self.last_finalized_conflu = Some(conflu_id.clone());
        self.conflu_trail.push(conflu_id.clone());
        if self.conflu_trail.len() > 16 {
            self.conflu_trail.remove(0);
        }

        let mut all_epoch_peers: HashSet<u64> = self
            .active_peers
            .keys()
            .copied()
            .chain(
                self.active_topic_peers
                    .values()
                    .flat_map(|s| s.iter().copied()),
            )
            .collect();
        all_epoch_peers.insert(self.id_u64);
        for peer in all_epoch_peers {
            self.meetings.record_meeting(peer, &conflu_id);
        }

        for (topic, peers) in self.active_topic_peers.drain() {
            if peers.is_empty() {
                continue;
            }
            let k = peers.len();
            if let Some(sample_sketch) = FracMinHashId::from_nodes(peers.into_iter()) {
                self.cliques
                    .entry(topic)
                    .and_modify(|c| c.observe(&sample_sketch, k))
                    .or_insert_with(|| CliqueState::new(sample_sketch, k));
            }
        }

        self.announced_this_epoch.clear();
        self.collected_bids.clear();
    }

    /// Builds a [`FracMinHashId`] for the currently active neighborhood (when at least one
    /// neighbor is present) or falls back to `last_finalized_conflu`.
    fn current_or_last_conflu(&self) -> Option<FracMinHashId> {
        if !self.active_peers.is_empty() {
            let members = std::iter::once(self.id_u64).chain(self.active_peers.keys().copied());
            FracMinHashId::from_nodes(members)
        } else {
            self.last_finalized_conflu.clone()
        }
    }

    /// Serializes `conflu_trail` into a distance-truncated [`PheromoneTrail`] using learned
    /// transition weights from [`ConfluGraph`] (`0.5` fallback for newly recorded hops).
    fn build_outgoing_trail(&self) -> PheromoneTrail {
        let mut hops = Vec::with_capacity(self.conflu_trail.len());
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
        PheromoneTrail::new(hops).truncate_by_hop_distance()
    }

    /// Evaluates every hop in a peer's incoming `LoRaBeacon` pheromone trail against all held
    /// `BundleTarget::Topic` bundles, proactively forging a Wi-Fi contact if the probability of
    /// reaching *at least one* subscriber to seed gossip meets `forge_threshold`.
    ///
    /// Skips bundles already delivered, currently awaiting a forged Wi-Fi rendezvous, or whose
    /// 8-byte `visited_custodians` FracMinHash sketch already contains `peer_u64` (preventing
    /// ping-pong relays and multi-hop cycles without extra control-plane overhead).
    fn evaluate_beacon_trail_for_topics(
        &mut self,
        now: Time,
        peer_u64: u64,
        trail: &PheromoneTrail,
        ctrl_out: &mut Vec<Transmission<OcfControlPlanePacket>>,
    ) {
        if trail.hops.is_empty() || self.bundles.is_empty() {
            return;
        }

        let trail_conflus: Vec<(ConfluKey, TruncatedFmhId, f64)> = trail
            .hops
            .iter()
            .map(|hop| {
                let key = self.graph.resolve_or_insert_truncated(&hop.conflu);
                (key, hop.conflu, hop.likelihood)
            })
            .collect();

        let candidate_bundles: Vec<(u64, u32)> = self
            .bundles
            .iter()
            .filter_map(|(&bid, b)| {
                if self.delivered.contains(&bid) || self.forged_windows.contains_key(&bid) {
                    return None;
                }
                if b.has_visited_custodian(peer_u64) {
                    return None;
                }
                match b.target {
                    BundleTarget::Topic(topic) => Some((bid, topic)),
                    BundleTarget::Node(_) => None,
                }
            })
            .collect();

        for (bid, topic) in candidate_bundles {
            let Some(clique) = self.cliques.get(&topic) else {
                continue;
            };

            let best_hop = trail_conflus
                .iter()
                .map(|(key, trunc_id, hop_likelihood)| {
                    let prob_one = clique.prob_at_least_one_in_truncated(trunc_id, *hop_likelihood);
                    (*key, prob_one)
                })
                .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

            if let Some((best_conflu_key, prob_one)) = best_hop {
                if prob_one >= self.cfg.forge_threshold {
                    if let Some(bundle) = self.bundles.get_mut(&bid) {
                        bundle.target_conflu = Some(best_conflu_key);
                    }
                    self.forge_contact(now, peer_u64, bid, Some(best_conflu_key), ctrl_out);
                }
            }
        }
    }

    /// Dispatches a single incoming LoRa Control Plane packet.
    fn handle_control_packet(
        &mut self,
        now: Time,
        pkt: OcfControlPlanePacket,
        ctrl_out: &mut Vec<Transmission<OcfControlPlanePacket>>,
    ) {
        match pkt {
            OcfControlPlanePacket::LoRaBeacon {
                from,
                from_u64,
                subscribed_topics,
                trail,
            } => {
                if from_u64 == self.id_u64 {
                    return;
                }
                self.peer_node_ids.insert(from_u64, from);
                let is_new = !self.active_peers.contains_key(&from_u64);
                self.active_peers.insert(from_u64, now);

                if is_new {
                    self.session.peer_join(now, from_u64);
                }

                for topic in subscribed_topics {
                    self.active_topic_peers
                        .entry(topic)
                        .or_default()
                        .insert(from_u64);
                }

                if let Some(anchor_conflu) = self.current_or_last_conflu() {
                    self.graph.ingest_pheromone(&anchor_conflu, &trail);
                    self.evaluate_beacon_trail_for_topics(now, from_u64, &trail, ctrl_out);
                }
            }

            OcfControlPlanePacket::BundleAnnounce {
                from_u64,
                bundle_id,
                target,
                ..
            } => {
                if from_u64 == self.id_u64 || self.delivered.contains(&bundle_id) {
                    return;
                }
                self.active_peers.insert(from_u64, now);

                let bid = self.compute_bid_for_target(&target);
                let reply = OcfControlPlanePacket::BidReply {
                    from: self.id.clone(),
                    from_u64: self.id_u64,
                    bundle_id,
                    bid,
                };
                ctrl_out.push(Transmission::new(now + 1, reply));
            }

            OcfControlPlanePacket::BidReply {
                from_u64,
                bundle_id,
                bid,
                ..
            } => {
                if !self.bundles.contains_key(&bundle_id) {
                    return;
                }
                self.active_peers.insert(from_u64, now);
                self.collected_bids.entry(bundle_id).or_default().push(bid);
            }

            OcfControlPlanePacket::ForgeRendezvous {
                from_u64,
                to_u64,
                bundle_id,
                ..
            } => {
                if to_u64 != self.id_u64 {
                    return;
                }
                self.active_peers.insert(from_u64, now);

                // Ignore rendezvous requests for bundles we already delivered or relayed
                if self.delivered.contains(&bundle_id) || self.relayed_bundles.contains(&bundle_id)
                {
                    return;
                }

                self.forged_windows.insert(
                    bundle_id,
                    ForgedWindow {
                        peer_u64: from_u64,
                        expires_at: now + self.cfg.rendezvous_ttl,
                        wifi_ready: true,
                    },
                );
                let ack = OcfControlPlanePacket::ForgeAck {
                    from: self.id.clone(),
                    from_u64: self.id_u64,
                    to_u64: from_u64,
                    bundle_id,
                };
                ctrl_out.push(Transmission::new(now + 1, ack));
            }

            OcfControlPlanePacket::ForgeAck {
                from_u64,
                to_u64,
                bundle_id,
                ..
            } => {
                if to_u64 != self.id_u64 {
                    return;
                }
                if let Some(win) = self.forged_windows.get_mut(&bundle_id) {
                    if win.peer_u64 == from_u64 {
                        win.wifi_ready = true;
                    }
                }
            }

            OcfControlPlanePacket::DeliveryReceipt { bundle_id, .. } => {
                self.delivered.insert(bundle_id);
                self.bundles.remove(&bundle_id);
                self.forged_windows.remove(&bundle_id);
                self.collected_bids.remove(&bundle_id);
            }
        }
    }

    /// Dispatches a single incoming Wi-Fi Mule Plane packet (`WiFiData` or `WiFiDataAck`).
    fn handle_mule_packet(
        &mut self,
        now: Time,
        pkt: OcfMulePacket,
        ctrl_out: &mut Vec<Transmission<OcfControlPlanePacket>>,
        mule_out: &mut Vec<Transmission<OcfMulePacket>>,
    ) {
        match pkt {
            OcfMulePacket::WiFiData {
                from_u64,
                to_u64,
                mut bundle,
                ..
            } => {
                if to_u64 != self.id_u64 {
                    return;
                }
                let bundle_id = bundle.id;
                let is_final_dst = match bundle.target {
                    BundleTarget::Node(dst) => dst == self.id_u64,
                    BundleTarget::Topic(topic) => self.local_subscriptions.contains(&topic),
                };

                if is_final_dst {
                    self.delivered.insert(bundle_id);
                    self.bundles.remove(&bundle_id);
                    ctrl_out.push(Transmission::new(
                        now + 1,
                        OcfControlPlanePacket::DeliveryReceipt {
                            from: self.id.clone(),
                            bundle_id,
                        },
                    ));
                } else if !self.delivered.contains(&bundle_id)
                    && !self.relayed_bundles.contains(&bundle_id)
                {
                    bundle.record_custodian(self.id_u64);
                    self.bundles.insert(bundle_id, bundle);
                }

                self.forged_windows.remove(&bundle_id);
                let ack = OcfMulePacket::WiFiDataAck {
                    from: self.id.clone(),
                    from_u64: self.id_u64,
                    to_u64: from_u64,
                    bundle_id,
                };
                mule_out.push(Transmission::new(now + 1, ack));
            }

            OcfMulePacket::WiFiDataAck {
                from_u64,
                to_u64,
                bundle_id,
                ..
            } => {
                if to_u64 != self.id_u64 {
                    return;
                }
                if let Some(win) = self.forged_windows.get(&bundle_id) {
                    if win.peer_u64 == from_u64 {
                        self.relayed_bundles.insert(bundle_id);
                        self.bundles.remove(&bundle_id);
                        self.forged_windows.remove(&bundle_id);
                        self.collected_bids.remove(&bundle_id);
                    }
                }
            }
        }
    }

    /// Drives direct delivery fast-paths, cooperative bundle announcements, and winner
    /// selection over the LoRa Control Plane.
    ///
    /// For each queued bundle not yet delivered or awaiting a forged Wi-Fi rendezvous:
    /// 1. Checks if the destination node or a topic subscriber is currently an active neighbor
    ///    and immediately forges a direct Wi-Fi contact.
    /// 2. Broadcasts a single `BundleAnnounce` per epoch to solicit `BidReply` scores from
    ///    active peers.
    /// 3. Evaluates collected bids—excluding any peer already recorded in the bundle's
    ///    8-byte `visited_custodians` sketch—and forges a Wi-Fi contact with the highest-scoring
    ///    carrier exceeding `holder_score + handoff_margin` and `forge_threshold`.
    fn drive_cooperative_forging(
        &mut self,
        now: Time,
        ctrl_out: &mut Vec<Transmission<OcfControlPlanePacket>>,
    ) {
        if self.active_peers.is_empty() {
            return;
        }

        let bundle_ids: Vec<u64> = self.bundles.keys().copied().collect();

        for bid in bundle_ids {
            if self.delivered.contains(&bid) || self.forged_windows.contains_key(&bid) {
                continue;
            }

            let target = self.bundles[&bid].target;

            // 1. Direct delivery fast-path: if destination node or topic subscriber is right here,
            // forge a Wi-Fi contact immediately without waiting for multi-hop bids
            if let Some(direct_peer) = self.find_direct_recipient(&target) {
                self.forge_contact(now, direct_peer, bid, None, ctrl_out);
                continue;
            }

            // 2. Announce bundle over the Control Plane to solicit cooperative bids
            if !self.announced_this_epoch.contains(&bid) {
                self.announced_this_epoch.insert(bid);
                let my_bid = self.compute_bid_for_target(&target);
                self.collected_bids.insert(bid, vec![my_bid]);

                let ann = OcfControlPlanePacket::BundleAnnounce {
                    from: self.id.clone(),
                    from_u64: self.id_u64,
                    bundle_id: bid,
                    target,
                };
                ctrl_out.push(Transmission::new(now + 1, ann));
                continue;
            }

            // 3. Evaluate collected bids (filtering out prior custodians) and forge a Wi-Fi
            // contact with the winning carrier
            if let Some(bids) = self.collected_bids.get(&bid) {
                let bundle_ref = &self.bundles[&bid];
                let eligible_bids: Vec<CarrierBid> = bids
                    .iter()
                    .copied()
                    .filter(|b| {
                        b.peer_id == self.id_u64 || !bundle_ref.has_visited_custodian(b.peer_id)
                    })
                    .collect();

                if eligible_bids.len() >= 2 {
                    if let Some(winner) = ConfluGraph::select_best_carrier(
                        self.id_u64,
                        &eligible_bids,
                        self.cfg.routing.handoff_margin,
                    ) {
                        if winner.score >= self.cfg.forge_threshold {
                            if let Some(b) = self.bundles.get_mut(&bid) {
                                b.target_conflu = winner.best_conflu;
                            }
                            self.forge_contact(
                                now,
                                winner.peer_id,
                                bid,
                                winner.best_conflu,
                                ctrl_out,
                            );
                        }
                    }
                }
            }
        }
    }

    /// Emits `WiFiData` frames on the Mule Plane for all confirmed forged contact windows.
    fn drive_wifi_transfers(&mut self, now: Time, mule_out: &mut Vec<Transmission<OcfMulePacket>>) {
        for (&bid, win) in &self.forged_windows {
            if !win.wifi_ready {
                continue;
            }
            if let Some(bundle) = self.bundles.get(&bid) {
                let pkt = OcfMulePacket::WiFiData {
                    from: self.id.clone(),
                    from_u64: self.id_u64,
                    to_u64: win.peer_u64,
                    bundle: bundle.clone(),
                };
                mule_out.push(Transmission::new(now + 1, pkt));
            }
        }
    }

    /// Opens a pending [`ForgedWindow`] and sends a `ForgeRendezvous` packet over LoRa.
    fn forge_contact(
        &mut self,
        now: Time,
        peer_u64: u64,
        bundle_id: u64,
        target_conflu: Option<ConfluKey>,
        ctrl_out: &mut Vec<Transmission<OcfControlPlanePacket>>,
    ) {
        logy!("debug", 
            "[t={now} node={}] forge_contact: peer={peer_u64}, bundle_id={bundle_id}, target_conflu={target_conflu:?}, expires_at={}",
            self.id_u64,
            now + self.cfg.rendezvous_ttl
        );
        self.forged_windows.insert(
            bundle_id,
            ForgedWindow {
                peer_u64,
                expires_at: now + self.cfg.rendezvous_ttl,
                wifi_ready: false,
            },
        );

        let pkt = OcfControlPlanePacket::ForgeRendezvous {
            from: self.id.clone(),
            from_u64: self.id_u64,
            to_u64: peer_u64,
            bundle_id,
            target_conflu,
        };
        ctrl_out.push(Transmission::new(now + 1, pkt));
    }
}
