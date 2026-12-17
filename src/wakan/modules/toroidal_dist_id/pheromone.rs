use std::collections::HashMap;

use super::{Point2D, PrecisionTier, ToroidalDist2D, TruncatedDistId};

/// Canonical 64-bit key for indexing `ConfluId`s in hash maps.
pub type ConfluKey = TruncatedDistId;

/// Lightweight deterministic PRNG (SplitMix64) so lottery sampling needs zero external crates.
#[derive(Debug, Clone)]
pub struct LotteryRng {
    state: u64,
}

impl LotteryRng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    #[inline]
    pub fn gen_range(&mut self, upper: u64) -> u64 {
        if upper <= 1 {
            return 0;
        }
        self.next_u64() % upper
    }
}

/// Bounded-memory encounter table (`NodeId -> ConfluKey -> ticket_count`) with
/// weighted ticket-lottery decay.
///
/// Whenever total stored tickets exceed `ticket_budget`, random ticket draws decrement
/// entries so frequent, repeatable meetings survive while one-off encounters fade out.
#[derive(Debug, Clone)]
pub struct MeetingCounts {
    counts: HashMap<u64, HashMap<ConfluKey, u8>>,
    total_tickets: u64,
    ticket_budget: u64,
    match_threshold: f64,
    rng: LotteryRng,
}

impl MeetingCounts {
    /// Creates a new `MeetingCounts` table with a fixed `ticket_budget` (e.g., `512` or `1024`)
    /// and a similarity threshold (`0.0..=1.0`, e.g., `0.75`) for merging repeat visits to the
    /// same `Conflu`.
    pub fn new(ticket_budget: u64, match_threshold: f64, seed: u64) -> Self {
        Self {
            counts: HashMap::new(),
            total_tickets: 0,
            ticket_budget: ticket_budget.max(16),
            match_threshold: match_threshold.clamp(0.1, 0.99),
            rng: LotteryRng::new(seed),
        }
    }

    /// Records meeting `peer_id` inside `conflu`, snapping to an existing `ConfluKey` for
    /// that peer if statistically similar, and running lottery decay if over budget.
    pub fn record_meeting(&mut self, peer_id: u64, conflu: &ToroidalDist2D) {
        let candidate_key = TruncatedDistId::from_dist(conflu, PrecisionTier::Bits64);

        // Snap to an existing ConfluKey for this peer if one already matches closely
        let target_key = self
            .counts
            .get(&peer_id)
            .and_then(|peer_map| {
                peer_map
                    .keys()
                    .filter_map(|&existing_key| {
                        let sim = existing_key.rehydrate().similarity(conflu);
                        if sim >= self.match_threshold {
                            Some((existing_key, sim))
                        } else {
                            None
                        }
                    })
                    .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
                    .map(|(k, _)| k)
            })
            .unwrap_or(candidate_key);

        let peer_map = self.counts.entry(peer_id).or_default();
        let entry = peer_map.entry(target_key).or_insert(0);
        if *entry < u8::MAX {
            *entry += 1;
            self.total_tickets += 1;
        }

        while self.total_tickets > self.ticket_budget {
            if !self.decay_one() {
                break;
            }
        }
    }

    /// Draws one weighted ticket across all `(NodeId, ConfluKey)` entries and decrements
    /// the winner's ticket count by 1 (removing the entry if it reaches 0).
    pub fn decay_one(&mut self) -> bool {
        if self.total_tickets == 0 {
            return false;
        }

        let mut target = self.rng.gen_range(self.total_tickets);
        let mut winner: Option<(u64, ConfluKey)> = None;

        'outer: for (&node_id, conflu_map) in &self.counts {
            for (&conflu_key, &count) in conflu_map {
                let c = count as u64;
                if target < c {
                    winner = Some((node_id, conflu_key));
                    break 'outer;
                }
                target -= c;
            }
        }

        if let Some((node_id, conflu_key)) = winner {
            let mut remove_peer = false;
            if let Some(conflu_map) = self.counts.get_mut(&node_id) {
                if let Some(count) = conflu_map.get_mut(&conflu_key) {
                    if *count <= 1 {
                        conflu_map.remove(&conflu_key);
                    } else {
                        *count -= 1;
                    }
                    self.total_tickets = self.total_tickets.saturating_sub(1);
                }
                remove_peer = conflu_map.is_empty();
            }
            if remove_peer {
                self.counts.remove(&node_id);
            }
            true
        } else {
            false
        }
    }

    /// Returns candidate `Conflu` distributions where `peer_id` has been met, along with
    /// normalized empirical meeting probabilities in `(0.0, 1.0]`.
    pub fn candidate_conflus_for_peer(&self, peer_id: u64) -> Vec<(ToroidalDist2D, f64)> {
        let Some(peer_map) = self.counts.get(&peer_id) else {
            return Vec::new();
        };
        let sum: u64 = peer_map.values().map(|&c| c as u64).sum();
        if sum == 0 {
            return Vec::new();
        }

        peer_map
            .iter()
            .map(|(key, &count)| (key.rehydrate(), (count as f64) / (sum as f64)))
            .collect()
    }

    /// Estimates the direct probability of encountering `peer_id` at `conflu`, combining
    /// empirical `MeetingCounts` history with geometric Gaussian point height as a fallback.
    pub fn meeting_likelihood(&self, peer_id: u64, conflu: &ToroidalDist2D) -> f64 {
        let history = self.candidate_conflus_for_peer(peer_id);
        let empirical = history
            .iter()
            .map(|(stored_dist, weight)| weight * stored_dist.similarity(conflu))
            .fold(0.0_f64, f64::max);

        let geometric = conflu.point_height(Point2D::from_u64(peer_id));
        empirical.max(geometric * 0.25)
    }

    pub fn total_tickets(&self) -> u64 {
        self.total_tickets
    }
}

/// A single hop inside a multi-hop pheromone trail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PheromoneHop {
    pub conflu: TruncatedDistId,
    /// Transition probability/likelihood along this hop in `(0.0, 1.0]`.
    pub likelihood: f64,
}

/// Ordered sequence of `Conflu` encounters (`C_0 -> C_1 -> ... -> C_tail`).
#[derive(Debug, Clone, PartialEq)]
pub struct PheromoneTrail {
    pub hops: Vec<PheromoneHop>,
}

impl PheromoneTrail {
    pub fn new(hops: Vec<PheromoneHop>) -> Self {
        Self { hops }
    }

    /// Quantizes each hop according to its distance from the trail's tail (`0..=1 -> 64b`,
    /// `2..=5 -> 48b`, `6..=13 -> 32b`, `14+ -> 16b`) for compact LoRa transmission.
    pub fn truncate_by_hop_distance(&self) -> Self {
        let len = self.hops.len();
        let hops = self
            .hops
            .iter()
            .enumerate()
            .map(|(idx, hop)| {
                let hops_from_tail = len.saturating_sub(1 + idx);
                let tier = PrecisionTier::for_hop_distance(hops_from_tail);
                PheromoneHop {
                    conflu: hop.conflu.truncate_to(tier),
                    likelihood: hop.likelihood,
                }
            })
            .collect();
        Self { hops }
    }
}

/// Directed contact graph of `Conflu` transitions learned from local movements and
/// backward-matched pheromone trails.
#[derive(Debug, Clone)]
pub struct ConfluGraph {
    /// Directed edge weights: `from_conflu -> (to_conflu -> accumulated_likelihood)`.
    pub(super) edges: HashMap<ConfluKey, HashMap<ConfluKey, f64>>,
    /// Similarity threshold used when matching rehydrated `ConfluId`s to known graph nodes.
    match_threshold: f64,
}

impl ConfluGraph {
    pub fn new(match_threshold: f64) -> Self {
        Self {
            edges: HashMap::new(),
            match_threshold: match_threshold.clamp(0.1, 0.99),
        }
    }

    /// Resolves a `ToroidalDist2D` to an existing canonical `ConfluKey` in the graph if one
    /// matches above `match_threshold`, or quantizes it as a new `Bits64` key.
    pub fn resolve_or_insert_key(&mut self, dist: &ToroidalDist2D) -> ConfluKey {
        let mut best: Option<(ConfluKey, f64)> = None;

        for (&src, dsts) in &self.edges {
            let sim = src.rehydrate().similarity(dist);
            if sim >= self.match_threshold && best.map_or(true, |(_, b_sim)| sim > b_sim) {
                best = Some((src, sim));
            }
            for &dst in dsts.keys() {
                let sim = dst.rehydrate().similarity(dist);
                if sim >= self.match_threshold && best.map_or(true, |(_, b_sim)| sim > b_sim) {
                    best = Some((dst, sim));
                }
            }
        }

        if let Some((key, _)) = best {
            key
        } else {
            let key = TruncatedDistId::from_dist(dist, PrecisionTier::Bits64);
            self.edges.entry(key).or_default();
            key
        }
    }

    /// Reinforces a directed transition `from -> to` observed directly by the local node.
    pub fn record_transition(&mut self, from: &ToroidalDist2D, to: &ToroidalDist2D, weight: f64) {
        if weight <= 0.0 {
            return;
        }
        let from_key = self.resolve_or_insert_key(from);
        let to_key = self.resolve_or_insert_key(to);
        if from_key == to_key {
            return;
        }
        let edge = self
            .edges
            .entry(from_key)
            .or_default()
            .entry(to_key)
            .or_insert(0.0);
        *edge = (*edge + weight).min(1.0);
    }
    /// Ingests an incoming PheromoneTrail arriving at current_conflu by matching the
    /// trail's tail to current_conflu and walking backward through incoming neighbors.
    ///
    /// Returns the number of hops successfully matched and reinforced in the graph.
    pub fn ingest_pheromone(
        &mut self,
        current_conflu: &ToroidalDist2D,
        trail: &PheromoneTrail,
    ) -> usize {
        let Some(tail_hop) = trail.hops.last() else {
            return 0;
        };
        // 1. Verify the tail of the pheromone matches current_conflu
        let tail_dist = tail_hop.conflu.rehydrate();
        if tail_dist.similarity(current_conflu) < self.match_threshold {
            return 0;
        }
        let mut downstream_key = self.resolve_or_insert_key(current_conflu);
        let mut reinforced = 0;
        // 2. Walk backward from len - 2 down to 0
        for hop in trail.hops.iter().rev().skip(1) {
            let hop_dist = hop.conflu.rehydrate();
            // Search existing incoming neighbors of downstream_key for the best match
            let matched_upstream = self
                .incoming_neighbors(downstream_key)
                .into_iter()
                .filter_map(|(cand_key, _)| {
                    let sim = cand_key.rehydrate().similarity(&hop_dist);
                    if sim >= self.match_threshold {
                        Some((cand_key, sim))
                    } else {
                        None
                    }
                })
                .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(k, _)| k)
                .unwrap_or_else(|| self.resolve_or_insert_key(&hop_dist));
            if matched_upstream != downstream_key {
                let entry = self
                    .edges
                    .entry(matched_upstream)
                    .or_default()
                    .entry(downstream_key)
                    .or_insert(0.0);
                *entry = (*entry + hop.likelihood).min(1.0);
                reinforced += 1;
            }
            downstream_key = matched_upstream;
        }
        reinforced
    }
    /// Returns all known incoming neighbors (upstream_key, edge_weight) pointing into target.
    pub fn incoming_neighbors(&self, target: ConfluKey) -> Vec<(ConfluKey, f64)> {
        self.edges
            .iter()
            .filter_map(|(&src, dsts)| dsts.get(&target).map(|&w| (src, w)))
            .collect()
    }
    /// Returns all outgoing neighbors (downstream_key, edge_weight) reachable from src.
    pub fn outgoing_neighbors(&self, src: ConfluKey) -> Vec<(ConfluKey, f64)> {
        self.edges
            .get(&src)
            .map(|dsts| dsts.iter().map(|(&d, &w)| (d, w)).collect())
            .unwrap_or_default()
    }
    /// Evaporates all edge weights by `decay_factor` in `(0.0, 1.0)` and prunes dead edges.
    pub fn evaporate(&mut self, decay_factor: f64, min_weight: f64) {
        let factor = decay_factor.clamp(0.0, 1.0);
        for dsts in self.edges.values_mut() {
            dsts.retain(|_, w| {
                *w *= factor;
                *w >= min_weight
            });
        }
        self.edges.retain(|_, dsts| !dsts.is_empty());
    }
}
