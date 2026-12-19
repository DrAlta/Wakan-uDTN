use std::collections::{HashMap, HashSet};

use crate::wakan::modules::ocf::{
    BundleTarget, OcfBundle, OcfConfig, OcfControlPlanePacket, OcfMulePacket,
};
use crate::wakan::modules::toroidal_dist_id::{
    CarrierBid, CliqueState, ConfluGraph, ConfluKey, ConfluSession, LeaveOutcome, MeetingCounts,
    PheromoneHop, PheromoneTrail, Point2D, PrecisionTier, RoutingTarget, SettleOutcome,
    ToroidalDist2D, TruncatedDistId,
};
use crate::wakan_sim::{NodeId, Time, Transmission};

/// Tracks an active Wi-Fi contact forged over the LoRa control plane.
#[derive(Debug, Clone)]
struct ForgedWindow {
    peer_u64: u64,
    expires_at: Time,
    wifi_ready: bool,
}

/// Opportunistic Contact Forging (OCF) Router.
///
/// Combines emergent repeating-plane `Conflu` / `Clique` discovery (`toroidal_dist_id`)
/// with dual-radio scheduling: LoRa negotiates paths and forges contacts on demand,
/// while Wi-Fi wakes strictly to transfer negotiated bundles.
#[derive(Debug, Clone)]
pub struct OcfRouter {
    id: NodeId,
    id_u64: u64,
    point: Point2D,
    cfg: OcfConfig,

    // Topological clustering & pub/sub communities
    session: ConfluSession,
    last_finalized_conflu: Option<ToroidalDist2D>,
    conflu_trail: Vec<ToroidalDist2D>,
    cliques: HashMap<u32, CliqueState>,
    active_topic_peers: HashMap<u32, HashMap<u64, Point2D>>,
    local_subscriptions: HashSet<u32>,

    // Empirical encounter memory & backward-chained contact graph
    meetings: MeetingCounts,
    graph: ConfluGraph,

    // Active neighborhood tracking (peer_u64 -> last_seen)
    active_peers: HashMap<u64, Time>,
    peer_node_ids: HashMap<u64, NodeId>,

    // Bundle storage & delivery suppression
    bundles: HashMap<u64, OcfBundle>,
    delivered: HashSet<u64>,
    next_bundle_id: u64,

    // Cooperative bidding & forged Wi-Fi rendezvous windows
    collected_bids: HashMap<u64, Vec<CarrierBid>>,
    announced_this_epoch: HashSet<u64>,
    forged_windows: HashMap<u64, ForgedWindow>,

    // Timers
    next_beacon: Time,
    next_evaporate: Time,
}

impl OcfRouter {
    pub fn new(id: NodeId, id_u64: u64, cfg: OcfConfig) -> Self {
        let point = Point2D::from_u64(id_u64);
        Self {
            id,
            id_u64,
            point,
            session: ConfluSession::new(point, cfg.beacon_interval, cfg.departure_threshold),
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
            cfg,
        }
    }

    /// Subscribes this node to a pub/sub topic so nearby peers update their `CliqueState`.
    pub fn subscribe(&mut self, topic: u32) {
        self.local_subscriptions.insert(topic);
    }

    /// Creates a new local bundle destined for a specific node or pub/sub topic.
    pub fn create_bundle(
        &mut self,
        now: Time,
        target: BundleTarget,
        size_bytes: usize,
    ) -> OcfBundle {
        let id = (self.id_u64 << 32) | (self.next_bundle_id & 0xFFFF_FFFF);
        self.next_bundle_id += 1;

        let bundle = OcfBundle {
            id,
            src: self.id_u64,
            target,
            created_at: now,
            ttl: self.cfg.default_ttl,
            size_bytes,
            target_conflu: None,
        };
        self.bundles.insert(id, bundle.clone());
        bundle
    }

    /// Returns true if the Wi-Fi radio currently has at least one active forged contact window.
    pub fn is_wifi_awake(&self) -> bool {
        !self.forged_windows.is_empty()
    }

    /// Main per-tick simulation step.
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

        // 3. Detect disconnected peers (timed out or no longer visible)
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

    fn find_direct_recipient(&self, target: &BundleTarget) -> Option<u64> {
        match target {
            BundleTarget::Node(dst) => {
                if self.active_peers.contains_key(dst) {
                    Some(*dst)
                } else {
                    None
                }
            }
            BundleTarget::Topic(topic) => self.active_topic_peers.get(topic).and_then(|peers| {
                peers
                    .keys()
                    .find(|p| self.active_peers.contains_key(p))
                    .copied()
            }),
        }
    }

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

    fn handle_peer_leave(&mut self, peer_u64: u64) {
        match self.session.peer_leave(peer_u64) {
            LeaveOutcome::PeerDeparted => {}
            LeaveOutcome::SelfDeparted(conflu_id) | LeaveOutcome::SessionEnded(conflu_id) => {
                self.finalize_conflu_epoch(conflu_id);
            }
        }
    }

    fn finalize_conflu_epoch(&mut self, conflu_id: ToroidalDist2D) {
        println!(
            "[node {}] finalize_conflu_epoch: conflu=({:.3}, {:.3}) sd=({:.3}, {:.3}), topics={:?}",
            self.id_u64,
            conflu_id.mean.0,
            conflu_id.mean.1,
            conflu_id.sd.0,
            conflu_id.sd.1,
            self.active_topic_peers.keys().collect::<Vec<_>>()
        );

        if let Some(prev) = self.last_finalized_conflu {
            self.graph.record_transition(&prev, &conflu_id, 0.5);
        }
        self.last_finalized_conflu = Some(conflu_id);
        self.conflu_trail.push(conflu_id);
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
                    .flat_map(|m| m.keys().copied()),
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
            let pts: Vec<Point2D> = peers.values().copied().collect();
            if let Some(sample_dist) = ToroidalDist2D::from_points(&pts, Some(self.point)) {
                self.cliques
                    .entry(topic)
                    .and_modify(|c| c.observe(&sample_dist, k))
                    .or_insert_with(|| CliqueState::new(sample_dist, k));
            }
        }

        self.announced_this_epoch.clear();
        self.collected_bids.clear();
    }

    fn current_or_last_conflu(&self) -> Option<ToroidalDist2D> {
        let mut pts = vec![self.point];
        pts.extend(self.active_peers.keys().map(|&id| Point2D::from_u64(id)));
        if pts.len() >= 2 {
            ToroidalDist2D::from_points(&pts, Some(self.point))
        } else {
            self.last_finalized_conflu
        }
    }

    fn build_outgoing_trail(&self) -> PheromoneTrail {
        let hops = self
            .conflu_trail
            .iter()
            .map(|dist| PheromoneHop {
                conflu: TruncatedDistId::from_dist(dist, PrecisionTier::Bits64),
                likelihood: 0.5,
            })
            .collect();
        PheromoneTrail::new(hops).truncate_by_hop_distance()
    }
    /// Scores every hop in a peer's incoming `LoRaBeacon` pheromone trail against all
    /// held `BundleTarget::Topic` bundles, proactively forging a Wi-Fi contact if the
    /// peer's trajectory intersects a matching subscriber `CliqueState`.
    fn evaluate_beacon_trail_for_topics(
        &mut self,
        now: Time,
        peer_u64: u64,
        trail: &PheromoneTrail,
        ctrl_out: &mut Vec<Transmission<OcfControlPlanePacket>>,
    ) {
        println!(
            "[node {} @ t={}] eval beacon from peer {}: trail_hops={}, held_bundles={}, known_cliques={:?}",
            self.id_u64,
            now,
            peer_u64,
            trail.hops.len(),
            self.bundles.len(),
            self.cliques.keys().collect::<Vec<_>>()
        );

        if trail.hops.is_empty() || self.bundles.is_empty() {
            return;
        }

        // Pre-rehydrate all hops in the incoming beacon trail once
        let trail_conflus: Vec<(ConfluKey, ToroidalDist2D, f64)> = trail
            .hops
            .iter()
            .map(|hop| {
                let dist = hop.conflu.rehydrate();
                let key = self.graph.resolve_or_insert_key(&dist);
                (key, dist, hop.likelihood)
            })
            .collect();

        // Collect candidate topic bundles not yet delivered or currently in a forged window
        let candidate_bundles: Vec<(u64, u32)> = self
            .bundles
            .iter()
            .filter_map(|(&bid, b)| {
                if self.delivered.contains(&bid) || self.forged_windows.contains_key(&bid) {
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

            // Find the hop along the peer's trail with the highest expected clique reach
            let best_hop = trail_conflus
                .iter()
                .map(|&(key, ref dist, hop_likelihood)| {
                    let expected = clique.expected_members_in(dist) * hop_likelihood;
                    (key, expected)
                })
                .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

            if let Some((best_conflu_key, expected_members)) = best_hop {
                println!(
                    "[node {} @ t={}] bundle={} topic={}: expected_members={:.4} (threshold={:.4})",
                    self.id_u64,
                    now,
                    bid,
                    topic,
                    expected_members,
                    self.cfg.min_expected_clique_members
                );
                if expected_members >= self.cfg.min_expected_clique_members {
                    if let Some(bundle) = self.bundles.get_mut(&bid) {
                        bundle.target_conflu = Some(best_conflu_key);
                    }
                    self.forge_contact(now, peer_u64, bid, Some(best_conflu_key), ctrl_out);
                }
            }
        }
    }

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
                    self.session
                        .peer_join(now, from_u64, Point2D::from_u64(from_u64));
                }

                for topic in subscribed_topics {
                    self.active_topic_peers
                        .entry(topic)
                        .or_default()
                        .insert(from_u64, Point2D::from_u64(from_u64));
                }

                // Backward-match incoming pheromone trail against current/latest Conflu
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

                // Wake Wi-Fi / mule radio and confirm rendezvous over control plane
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
                bundle,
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
                    // Broadcast control-plane delivery receipt so upstream custodians despawn copies
                    ctrl_out.push(Transmission::new(
                        now + 1,
                        OcfControlPlanePacket::DeliveryReceipt {
                            from: self.id.clone(),
                            bundle_id,
                        },
                    ));
                } else if !self.delivered.contains(&bundle_id) {
                    self.bundles.insert(bundle_id, bundle);
                }

                // Commit custody transfer over the mule plane (`Spaghettification` Phase 3)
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
                        // Custody committed: despawn local copy and put Wi-Fi back to sleep
                        self.bundles.remove(&bundle_id);
                        self.forged_windows.remove(&bundle_id);
                        self.collected_bids.remove(&bundle_id);
                    }
                }
            }
        }
    }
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

            // 3. Evaluate collected bids and forge a Wi-Fi contact with the winning carrier
            if let Some(bids) = self.collected_bids.get(&bid) {
                if bids.len() >= 2 {
                    if let Some(winner) = ConfluGraph::select_best_carrier(
                        self.id_u64,
                        bids,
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

    fn forge_contact(
        &mut self,
        now: Time,
        peer_u64: u64,
        bundle_id: u64,
        target_conflu: Option<ConfluKey>,
        ctrl_out: &mut Vec<Transmission<OcfControlPlanePacket>>,
    ) {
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
