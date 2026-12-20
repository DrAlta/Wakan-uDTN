//! Bounded encounter memory ([`MeetingCounts`]), distance-adaptive pheromone trails
//! ([`PheromoneTrail`]), and backward-chained contact graph routing ([`ConfluGraph`])
//! backed by [`FracMinHashId`] and [`TruncatedFmhId`].

use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashMap, HashSet},
};

use crate::wakan::modules::{
    conflu::{CarrierBid, HeapEntry, RoutingConfig, RoutingTarget},
    frac_min_hash::{FracMinHashId, PrecisionTier, TruncatedFmhId},
};

/// Canonical 64-bit key (`4 × 16-bit` sorted FracMinHash fingerprints) indexing `Conflu` vertices.
pub type ConfluKey = TruncatedFmhId;

/// Learning rate used for exponential moving average (EMA) edge-weight updates in [`ConfluGraph`].
const EDGE_EMA_ALPHA: f64 = 0.35;

/// Lightweight deterministic PRNG (SplitMix64) used for weighted ticket-lottery decay.
#[derive(Debug, Clone)]
pub struct LotteryRng {
    state: u64,
}

impl LotteryRng {
    /// Seeds a new [`LotteryRng`] with the given 64-bit value.
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Advances the generator and returns the next pseudo-random `u64`.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Returns a uniform integer in `0..upper` (or `0` when `upper <= 1`).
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
/// Whenever total stored tickets exceed `ticket_budget`, random weighted draws decrement
/// entries so frequent, repeatable encounters survive while one-off meetings fade out.
#[derive(Debug, Clone)]
pub struct MeetingCounts {
    counts: HashMap<u64, HashMap<ConfluKey, u8>>,
    total_tickets: u64,
    ticket_budget: u64,
    match_threshold: f64,
    rng: LotteryRng,
}

impl MeetingCounts {
    /// Creates a new [`MeetingCounts`] table with a fixed `ticket_budget` and a
    /// symmetric containment threshold (`0.1..=0.99`) for snapping repeat visits to the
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

    /// Records meeting `peer_id` inside `conflu`, snapping to an existing [`ConfluKey`] for
    /// that peer if symmetric containment meets `match_threshold`, and running lottery decay
    /// whenever `total_tickets > ticket_budget`.
    pub fn record_meeting(&mut self, peer_id: u64, conflu: &FracMinHashId) {
        let candidate_key = TruncatedFmhId::from_sketch(conflu, PrecisionTier::Bits64);

        let target_key = self
            .counts
            .get(&peer_id)
            .and_then(|peer_map| {
                peer_map
                    .keys()
                    .filter_map(|&existing_key| {
                        let sim = existing_key.symmetric_containment(&candidate_key);
                        if sim >= self.match_threshold {
                            Some((existing_key, sim))
                        } else {
                            None
                        }
                    })
                    .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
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
    /// the winner's ticket count by 1, pruning entries that reach 0.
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

    /// Returns candidate `(ConfluKey, empirical_weight)` pairs where `peer_id` has been met,
    /// with weights normalized to sum to `1.0`.
    pub fn candidate_conflus_for_peer(&self, peer_id: u64) -> Vec<(ConfluKey, f64)> {
        let Some(peer_map) = self.counts.get(&peer_id) else {
            return Vec::new();
        };
        let sum: u64 = peer_map.values().map(|&c| c as u64).sum();
        if sum == 0 {
            return Vec::new();
        }

        peer_map
            .iter()
            .map(|(&key, &count)| (key, (count as f64) / (sum as f64)))
            .collect()
    }

    /// Estimates the direct probability of encountering `peer_id` at `conflu_key`, combining
    /// empirical `MeetingCounts` history with FracMinHash point membership as a fallback.
    pub fn meeting_likelihood(&self, peer_id: u64, conflu_key: &ConfluKey) -> f64 {
        let history = self.candidate_conflus_for_peer(peer_id);
        let empirical = history
            .iter()
            .map(|(stored_key, weight)| weight * stored_key.symmetric_containment(conflu_key))
            .fold(0.0_f64, f64::max);

        let sketch = conflu_key.rehydrate();
        let membership = match sketch.contains_node(peer_id) {
            Some(true) => 0.5,
            Some(false) => 0.0,
            None => (1.0 / sketch.estimated_cardinality().max(1.0)) * 0.25,
        };

        empirical.max(membership)
    }

    /// Total number of active lottery tickets currently stored across all peers.
    pub fn total_tickets(&self) -> u64 {
        self.total_tickets
    }
}

/// A single hop inside a multi-hop pheromone trail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PheromoneHop {
    /// Distance-truncated FracMinHash identifier of the `Conflu` at this hop.
    pub conflu: TruncatedFmhId,
    /// Transition likelihood along this hop in `(0.0, 1.0]`.
    pub likelihood: f64,
}

/// Ordered sequence of `Conflu` encounters (`C_0 -> C_1 -> ... -> C_tail`).
#[derive(Debug, Clone, PartialEq)]
pub struct PheromoneTrail {
    /// Hops ordered from oldest (`0`) to most recent (`len - 1`).
    pub hops: Vec<PheromoneHop>,
}

impl PheromoneTrail {
    /// Wraps a sequence of [`PheromoneHop`]s into a [`PheromoneTrail`].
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
    /// Directed edge weights: `from_conflu -> (to_conflu -> transition_likelihood)`.
    pub(super) edges: HashMap<ConfluKey, HashMap<ConfluKey, f64>>,
    /// Minimum symmetric containment required to snap a `Conflu` onto an existing graph vertex.
    match_threshold: f64,
}

impl ConfluGraph {
    /// Creates an empty [`ConfluGraph`] with the given `match_threshold` (`0.1..=0.99`).
    pub fn new(match_threshold: f64) -> Self {
        Self {
            edges: HashMap::new(),
            match_threshold: match_threshold.clamp(0.1, 0.99),
        }
    }

    /// Resolves a [`FracMinHashId`] to an existing canonical [`ConfluKey`] (`Bits64`) in the
    /// graph if symmetric containment meets `match_threshold`, or inserts a new `Bits64` key.
    pub fn resolve_or_insert_key(&mut self, sketch: &FracMinHashId) -> ConfluKey {
        let candidate = TruncatedFmhId::from_sketch(sketch, PrecisionTier::Bits64);
        self.resolve_or_insert_truncated(&candidate)
    }

    /// Resolves a wire-quantized [`TruncatedFmhId`] (at any precision tier) against existing
    /// graph vertices, inserting `query` at its observed [`PrecisionTier`] if none matches.
    ///
    /// Keeping vertices at their true observed precision ensures later queries compare at
    /// `min(stored.tier, query.tier)` rather than treating rehydrated midpoint bits as exact.
    pub fn resolve_or_insert_truncated(&mut self, query: &TruncatedFmhId) -> ConfluKey {
        let mut best: Option<(ConfluKey, f64)> = None;

        for (&src, dsts) in &self.edges {
            let sim = src.symmetric_containment(query);
            if sim >= self.match_threshold && best.map_or(true, |(_, b_sim)| sim > b_sim) {
                best = Some((src, sim));
            }
            for &dst in dsts.keys() {
                let sim = dst.symmetric_containment(query);
                if sim >= self.match_threshold && best.map_or(true, |(_, b_sim)| sim > b_sim) {
                    best = Some((dst, sim));
                }
            }
        }

        if let Some((key, _)) = best {
            key
        } else {
            self.edges.entry(*query).or_default();
            *query
        }
    }


    /// Reinforces a directed transition `from -> to` using an exponential moving average (EMA)
    /// so repeated observations converge smoothly toward `weight` without saturating at `1.0`.
    pub fn record_transition(&mut self, from: &FracMinHashId, to: &FracMinHashId, weight: f64) {
        let obs = weight.clamp(0.0, 1.0);
        if obs <= 0.0 {
            return;
        }
        let from_key = self.resolve_or_insert_key(from);
        let to_key = self.resolve_or_insert_key(to);
        if from_key == to_key {
            return;
        }
        let dsts = self.edges.entry(from_key).or_default();
        match dsts.get_mut(&to_key) {
            Some(edge) => {
                *edge = (*edge + EDGE_EMA_ALPHA * (obs - *edge)).clamp(0.0, 1.0);
            }
            None => {
                dsts.insert(to_key, obs);
            }
        }
    }

    /// Returns the learned transition weight for `from -> to` if present in the graph.
    pub fn edge_weight(&self, from: &FracMinHashId, to: &FracMinHashId) -> Option<f64> {
        let from_q = TruncatedFmhId::from_sketch(from, PrecisionTier::Bits64);
        let to_q = TruncatedFmhId::from_sketch(to, PrecisionTier::Bits64);

        let src_key = self
            .all_keys()
            .into_iter()
            .filter_map(|k| {
                let s = k.symmetric_containment(&from_q);
                (s >= self.match_threshold).then_some((k, s))
            })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
            .map(|(k, _)| k)?;

        let dsts = self.edges.get(&src_key)?;
        dsts.iter()
            .filter_map(|(&k, &w)| {
                let s = k.symmetric_containment(&to_q);
                (s >= self.match_threshold).then_some((w, s))
            })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
            .map(|(w, _)| w)
    }

    /// Ingests an incoming [`PheromoneTrail`] arriving at `current_conflu` by matching the
    /// trail's tail against `current_conflu` and walking backward through consecutive
    /// `(upstream, downstream)` hop pairs.
    ///
    /// Each `downstream_hop.likelihood` represents the transition probability along the
    /// edge `upstream -> downstream` and is merged into [`ConfluGraph`] via exponential
    /// moving average (EMA).
    ///
    /// Returns the number of hops successfully matched and reinforced in the graph.
    pub fn ingest_pheromone(
        &mut self,
        current_conflu: &FracMinHashId,
        trail: &PheromoneTrail,
    ) -> usize {
        let Some(tail_hop) = trail.hops.last() else {
            return 0;
        };

        let current_key = TruncatedFmhId::from_sketch(current_conflu, PrecisionTier::Bits64);
        if tail_hop.conflu.symmetric_containment(&current_key) < self.match_threshold {
            return 0;
        }

        let mut downstream_key = self.resolve_or_insert_key(current_conflu);
        let mut reinforced = 0;

        for pair in trail.hops.windows(2).rev() {
            let upstream_hop = &pair[0];
            let downstream_hop = &pair[1];

            let matched_upstream = self
                .incoming_neighbors(downstream_key)
                .into_iter()
                .filter_map(|(cand_key, _)| {
                    let sim = cand_key.symmetric_containment(&upstream_hop.conflu);
                    if sim >= self.match_threshold {
                        Some((cand_key, sim))
                    } else {
                        None
                    }
                })
                .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
                .map(|(k, _)| k)
                .unwrap_or_else(|| self.resolve_or_insert_truncated(&upstream_hop.conflu));

            if matched_upstream != downstream_key {
                let obs = downstream_hop.likelihood.clamp(0.0, 1.0);
                let dsts = self.edges.entry(matched_upstream).or_default();
                match dsts.get_mut(&downstream_key) {
                    Some(edge) => {
                        *edge = (*edge + EDGE_EMA_ALPHA * (obs - *edge)).clamp(0.0, 1.0);
                    }
                    None => {
                        dsts.insert(downstream_key, obs);
                    }
                }
                reinforced += 1;
            }
            downstream_key = matched_upstream;
        }

        reinforced
    }

    /// Returns all known incoming neighbors `(upstream_key, edge_weight)` pointing into `target`.
    pub fn incoming_neighbors(&self, target: ConfluKey) -> Vec<(ConfluKey, f64)> {
        self.edges
            .iter()
            .filter_map(|(&src, dsts)| dsts.get(&target).map(|&w| (src, w)))
            .collect()
    }

    /// Returns all outgoing neighbors `(downstream_key, edge_weight)` reachable from `src`.
    pub fn outgoing_neighbors(&self, src: ConfluKey) -> Vec<(ConfluKey, f64)> {
        self.edges
            .get(&src)
            .map(|dsts| dsts.iter().map(|(&d, &w)| (d, w)).collect())
            .unwrap_or_default()
    }

    /// Evaporates all edge weights by `decay_factor` in `(0.0, 1.0)` and prunes edges below `min_weight`.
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

    /// Returns all unique [`ConfluKey`] vertices currently present in the graph.
    pub fn all_keys(&self) -> HashSet<ConfluKey> {
        let mut keys = HashSet::new();
        for (&src, dsts) in &self.edges {
            keys.insert(src);
            keys.extend(dsts.keys().copied());
        }
        keys
    }

    /// Step 1: Computes the likelihood of `target` meeting every known `Conflu` in the graph,
    /// filtering out candidates below `min_likelihood`.
    pub fn score_target_conflus(
        &self,
        target: &RoutingTarget<'_>,
        meetings: &MeetingCounts,
        min_likelihood: f64,
    ) -> HashMap<ConfluKey, f64> {
        let mut scores = HashMap::new();

        for key in self.all_keys() {
            let likelihood = match target {
                RoutingTarget::Node(dst_id) => {
                    let sketch = key.rehydrate();
                    let direct = match sketch.contains_node(*dst_id) {
                        Some(true) => 1.0,
                        Some(false) => 0.0,
                        None => 1.0 / sketch.estimated_cardinality().max(1.0),
                    };
                    let empirical = meetings.meeting_likelihood(*dst_id, &key);
                    direct.max(empirical)
                }
                RoutingTarget::Clique(clique) => {
                    let clique_q = TruncatedFmhId::from_sketch(&clique.sketch, key.tier);
                    let containment = clique_q.containment(&key);
                    let prob_one = clique.prob_at_least_one_in_truncated(&key, 1.0);
                    (containment * prob_one).sqrt()
                }
            };

            if likelihood >= min_likelihood {
                scores.insert(key, likelihood.clamp(0.0, 1.0));
            }
        }

        scores
    }

    /// Step 2: Computes the probability of a message starting at `root` reaching every other
    /// `Conflu` in the graph using:
    /// 1. Maximum-probability Shortest-Path Tree (SPT) initialization.
    /// 2. Damped Belief Propagation across non-SPT edges:
    ///    - Forward/cross edges (`v != spt_parent[u]`): propagate `belief[u] * edge_w * penalty`.
    ///    - Reverse edge back to SPT parent (`v == spt_parent[u]`): propagate strictly the
    ///      surplus `(belief[u] - init_val[u]) * edge_w * penalty` to prevent echo feedback.
    pub fn compute_reachability_from(
        &self,
        root: ConfluKey,
        cfg: &RoutingConfig,
    ) -> HashMap<ConfluKey, f64> {
        let mut init_val: HashMap<ConfluKey, f64> = HashMap::new();
        let mut spt_parent: HashMap<ConfluKey, ConfluKey> = HashMap::new();
        let mut heap = BinaryHeap::new();

        init_val.insert(root, 1.0);
        heap.push(HeapEntry {
            prob: 1.0,
            node: root,
        });

        // 2a. Build Shortest-Path Tree (maximizing product of edge likelihoods)
        while let Some(HeapEntry { prob, node }) = heap.pop() {
            if prob < init_val.get(&node).copied().unwrap_or(0.0) {
                continue;
            }

            for (next, edge_w) in self.outgoing_neighbors(node) {
                let cand = (prob * edge_w).clamp(0.0, 1.0);
                if cand > init_val.get(&next).copied().unwrap_or(0.0) {
                    init_val.insert(next, cand);
                    spt_parent.insert(next, node);
                    heap.push(HeapEntry {
                        prob: cand,
                        node: next,
                    });
                }
            }
        }

        // 2b. Belief Propagation over non-SPT edges
        let mut belief = init_val.clone();
        let penalty = cfg.non_spt_penalty.clamp(0.0, 1.0);

        let mut order: Vec<(ConfluKey, f64)> = init_val.iter().map(|(&k, &v)| (k, v)).collect();
        order.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal));

        let mut sent_on_edge: HashMap<(ConfluKey, ConfluKey), f64> = HashMap::new();

        for _iter in 0..cfg.bp_iterations {
            for &(u, u_init) in &order {
                let u_val = belief.get(&u).copied().unwrap_or(0.0);
                if u_val <= 0.0 {
                    continue;
                }

                let parent_of_u = spt_parent.get(&u).copied();

                for (v, edge_w) in self.outgoing_neighbors(u) {
                    if v == root || spt_parent.get(&v) == Some(&u) {
                        continue;
                    }

                    let effective_signal = if Some(v) == parent_of_u {
                        (u_val - u_init).max(0.0)
                    } else {
                        u_val
                    };

                    let target_contrib = (effective_signal * edge_w * penalty).clamp(0.0, 1.0);
                    let prev_contrib = sent_on_edge.get(&(u, v)).copied().unwrap_or(0.0);
                    let delta_contrib = (target_contrib - prev_contrib).max(0.0);

                    if delta_contrib > 1e-9 {
                        sent_on_edge.insert((u, v), target_contrib);
                        let v_cur = belief.get(&v).copied().unwrap_or(0.0);
                        let updated = 1.0 - (1.0 - v_cur) * (1.0 - delta_contrib);
                        belief.insert(v, updated);
                    }
                }
            }
        }

        belief
    }

    /// Step 3: Evaluates a single node's cooperative bid for carrying a bundle toward `target`,
    /// combining its entry probabilities into candidate `Conflu`s, graph reachability, and
    /// target meeting likelihoods.
    pub fn evaluate_node_bid(
        &mut self,
        node_id: u64,
        active_conflu: Option<&FracMinHashId>,
        target: &RoutingTarget<'_>,
        meetings: &MeetingCounts,
        cfg: &RoutingConfig,
    ) -> CarrierBid {
        let target_scores = self.score_target_conflus(target, meetings, cfg.min_target_likelihood);
        if target_scores.is_empty() {
            return CarrierBid {
                peer_id: node_id,
                score: 0.0,
                best_conflu: None,
            };
        }

        let mut entry_conflus: Vec<(ConfluKey, f64)> = Vec::new();
        if let Some(curr) = active_conflu {
            let k = self.resolve_or_insert_key(curr);
            entry_conflus.push((k, 1.0));
        }
        for (hist_key, weight) in meetings.candidate_conflus_for_peer(node_id) {
            let k = self.resolve_or_insert_truncated(&hist_key);
            entry_conflus.push((k, weight));
        }

        let mut best_score = 0.0;
        let mut best_conflu = None;

        for (entry_key, entry_prob) in entry_conflus {
            let reachability = self.compute_reachability_from(entry_key, cfg);

            for (&target_key, &dst_meet_prob) in &target_scores {
                let msg_reach_prob = reachability.get(&target_key).copied().unwrap_or(0.0);
                let total = entry_prob * msg_reach_prob * dst_meet_prob;

                if total > best_score {
                    best_score = total;
                    best_conflu = Some(target_key);
                }
            }
        }

        CarrierBid {
            peer_id: node_id,
            score: best_score,
            best_conflu,
        }
    }

    /// Step 4: Selects the single best peer carrier from `bids` if one exceeds
    /// `holder_score + handoff_margin`, or returns `None` if the current holder should retain it.
    pub fn select_best_carrier(
        holder_id: u64,
        bids: &[CarrierBid],
        handoff_margin: f64,
    ) -> Option<CarrierBid> {
        let holder_score = bids
            .iter()
            .find(|b| b.peer_id == holder_id)
            .map(|b| b.score)
            .unwrap_or(0.0);

        bids.iter()
            .filter(|b| b.peer_id != holder_id && b.score > holder_score + handoff_margin)
            .max_by(|a, b| a.score.partial_cmp(&b.score).unwrap_or(Ordering::Equal))
            .copied()
    }
}
