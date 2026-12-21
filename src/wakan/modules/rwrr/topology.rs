//! Self-contained topological map, encounter memory, capacity tracking, and SPT + Belief
//! Propagation routing heuristic for RwRR, built directly on [`frac_min_hash`](crate::wakan::modules::frac_min_hash).
//!
//! Includes:
//! - [`ConfluSession`]: Zero-config Welford online arrival wave debouncing and [`FracMinHashId`]
//!   containment detection for `Conflu` departures and traveling-party arrivals.
//! - [`MeetingCounts`]: Bounded ticket-lottery encounter memory with cycle-presence weighting.
//! - [`ConfluCapacityTable`]: Bounded EMA table of aggregate `Rama Drove` free buffer capacity
//!   per `Conflu`, evicting the lowest-capacity `Conflu` when full.
//! - [`ConfluGraph`]: Directed contact graph with EMA edge updates, backward pheromone trail
//!   ingestion, 4-bit freshness `rekey_vertex` drift tracking, Shortest-Path Tree (SPT) + damped
//!   Belief Propagation, and `Rama Hub` fallback scoring.

use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashMap, HashSet},
};

use crate::wakan::modules::{
    frac_min_hash::{FracMinHashId, PrecisionTier, TruncatedFmhId},
    rwrr::{
        config::RwrrConfig,
        packets::{ConfluKey, PheromoneTrail, TrajectoryBid},
    },
};

/// Learning rate used for exponential moving average (EMA) updates in [`ConfluGraph`] and
/// [`ConfluCapacityTable`].
const EDGE_EMA_ALPHA: f64 = 0.35;

/// Outcome of flushing settled `newbies` after the adaptive arrival window expires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettleOutcome {
    /// No pending newbies to process.
    NoChange,
    /// Initial `Conflu` formed from a solo state, or arriving peers merged into the current party.
    MergedIntoCurrent,
    /// Newbies represent a distinct gathering: emits the finalized transit [`FracMinHashId`]
    /// of the prior party and transitions the session into the new `Conflu`.
    EnteredNewConflu(FracMinHashId),
}

/// Outcome of a peer disconnecting from the current [`ConfluSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaveOutcome {
    /// The disconnected peer left the meeting spot; the local node remains in the same `Conflu`.
    PeerDeparted,
    /// The local node left the meeting spot behind; emits the finalized [`FracMinHashId`] of
    /// the departed spot and continues with any remaining co-travelers.
    SelfDeparted(FracMinHashId),
    /// The last peer disconnected and the local neighborhood is now empty; emits the
    /// finalized [`FracMinHashId`] of the ended session.
    SessionEnded(FracMinHashId),
}

/// Tracks active and historical neighborhood peers with a self-calibrating Welford
/// `newbies` debounce window and [`FracMinHashId`] containment split detection.
#[derive(Debug, Clone)]
pub struct ConfluSession {
    self_id: u64,
    oldbies: HashSet<u64>,
    history: HashSet<u64>,
    newbies: HashSet<u64>,
    est_size: f64,

    heartbeat_interval: f64,
    last_join_time: Option<u64>,
    delta_count: u64,
    delta_mean: f64,
    delta_m2: f64,

    deferred_outcome: Option<SettleOutcome>,
    departure_threshold: f64,
}

impl ConfluSession {
    /// Creates a new [`ConfluSession`] seeded with `count = 1` so `mean + 1 SD == heartbeat_interval`.
    pub fn new(self_id: u64, heartbeat_interval: u64, departure_threshold: f64) -> Self {
        let hb = (heartbeat_interval.max(1)) as f64;
        let init_mean = 0.5 * hb;
        let init_sd = 0.5 * hb;

        Self {
            self_id,
            oldbies: HashSet::new(),
            history: HashSet::new(),
            newbies: HashSet::new(),
            est_size: 1.0,
            heartbeat_interval: hb,
            last_join_time: None,
            delta_count: 1,
            delta_mean: init_mean,
            delta_m2: init_sd * init_sd,
            deferred_outcome: None,
            departure_threshold: departure_threshold.clamp(1e-4, 0.99),
        }
    }

    /// Returns `(mean, sd)` of inter-arrival intervals from Welford's online state.
    #[inline]
    pub fn arrival_distribution(&self) -> (f64, f64) {
        let sd = if self.delta_count <= 1 {
            self.delta_m2.sqrt()
        } else {
            (self.delta_m2 / (self.delta_count - 1) as f64)
                .sqrt()
                .max(0.25 * self.delta_mean)
                .max(1.0)
        };
        (self.delta_mean, sd)
    }

    #[inline]
    fn within_one_sd(dt: f64, mean: f64, sd: f64) -> bool {
        dt <= mean + sd
    }

    /// Records a newly discovered neighbor at timestamp `now`.
    pub fn peer_join(&mut self, now: u64, peer_id: u64) {
        if peer_id == self.self_id
            || self.oldbies.contains(&peer_id)
            || self.newbies.contains(&peer_id)
        {
            return;
        }

        if let Some(prev_t) = self.last_join_time {
            let dt = now.saturating_sub(prev_t) as f64;
            let (mean, sd) = self.arrival_distribution();

            if !Self::within_one_sd(dt, mean, sd) {
                let outcome = self.flush_settled_newbies();
                if matches!(outcome, SettleOutcome::EnteredNewConflu(_)) {
                    self.deferred_outcome = Some(outcome);
                }
                self.reset_wave_stats();
            }
        }

        if let Some(prev_t) = self.last_join_time {
            let dt = now.saturating_sub(prev_t) as f64;
            self.delta_count += 1;
            let d1 = dt - self.delta_mean;
            self.delta_mean += d1 / (self.delta_count as f64);
            let d2 = dt - self.delta_mean;
            self.delta_m2 += d1 * d2;
        }

        self.newbies.insert(peer_id);
        self.last_join_time = Some(now);
    }

    /// Advances the adaptive arrival timer and flushes `newbies` once the wave settles.
    pub fn tick(&mut self, now: u64) -> SettleOutcome {
        if let Some(outcome) = self.deferred_outcome.take() {
            return outcome;
        }

        let Some(last_t) = self.last_join_time else {
            return SettleOutcome::NoChange;
        };
        if self.newbies.is_empty() {
            return SettleOutcome::NoChange;
        }

        let (mean, sd) = self.arrival_distribution();
        let silence_dt = now.saturating_sub(last_t) as f64;

        if !Self::within_one_sd(silence_dt, mean, sd) {
            let outcome = self.flush_settled_newbies();
            self.reset_wave_stats();
            outcome
        } else {
            SettleOutcome::NoChange
        }
    }

    fn reset_wave_stats(&mut self) {
        let init_mean = 0.5 * self.heartbeat_interval;
        let init_sd = 0.5 * self.heartbeat_interval;
        self.last_join_time = None;
        self.delta_count = 1;
        self.delta_mean = init_mean;
        self.delta_m2 = init_sd * init_sd;
    }

    /// Handles a neighbor disconnecting or timing out and detects whether the local node
    /// has left the current `Conflu` behind.
    // In ConfluSession::peer_leave (src/wakan/modules/rwrr/topology.rs):
    pub fn peer_leave(&mut self, peer_id: u64) -> LeaveOutcome {
        if self.oldbies.is_empty() && self.newbies.contains(&peer_id) {
            let short_sketch = self.compute_sketch(&self.newbies, true);
            self.newbies.remove(&peer_id);
            if self.newbies.is_empty() {
                self.reset_wave_stats();
                return match short_sketch {
                    Some(id) => LeaveOutcome::SessionEnded(id),
                    None => LeaveOutcome::PeerDeparted,
                };
            }
            return LeaveOutcome::PeerDeparted;
        }

        self.oldbies.remove(&peer_id);

        if self.history.is_empty() {
            return LeaveOutcome::PeerDeparted;
        }

        let hist_sketch = self.compute_sketch(&self.history, true);

        if self.oldbies.is_empty() {
            if !self.newbies.is_empty() {
                self.oldbies = std::mem::take(&mut self.newbies);
                self.history = self.oldbies.clone();
                self.est_size = (self.oldbies.len() + 1) as f64;
                self.reset_wave_stats();
                return match hist_sketch {
                    Some(id) => LeaveOutcome::SelfDeparted(id),
                    None => LeaveOutcome::PeerDeparted,
                };
            }

            self.history.clear();
            self.est_size = 1.0;
            self.reset_wave_stats();
            return match hist_sketch {
                Some(id) => LeaveOutcome::SessionEnded(id),
                None => LeaveOutcome::PeerDeparted,
            };
        }

        let curr_sketch = self.compute_sketch(&self.oldbies, true);

        if let (Some(hist), Some(curr)) = (hist_sketch, curr_sketch) {
            let containment = hist.containment(&curr);
            if containment < self.departure_threshold {
                self.history = self.oldbies.clone();
                self.est_size = (self.oldbies.len() + 1) as f64;
                return LeaveOutcome::SelfDeparted(hist);
            }
        }
        LeaveOutcome::PeerDeparted
    }

    /// Number of settled peers currently in `oldbies` (excluding self).
    pub fn current_peer_count(&self) -> usize {
        self.oldbies.len()
    }

    fn flush_settled_newbies(&mut self) -> SettleOutcome {
        if self.newbies.is_empty() {
            return SettleOutcome::NoChange;
        }

        if self.oldbies.is_empty() {
            self.oldbies = std::mem::take(&mut self.newbies);
            self.history = self.oldbies.clone();
            self.est_size = (self.oldbies.len() + 1) as f64;
            return SettleOutcome::MergedIntoCurrent;
        }

        let old_sketch = self.compute_sketch(&self.oldbies, true);
        let new_sketch = self.compute_sketch(&self.newbies, false);
        let newbie_count = self.newbies.len();

        let is_new_conflu = match (old_sketch.as_ref(), new_sketch.as_ref()) {
            (Some(old_s), Some(new_s)) => {
                let overlap = new_s.containment(old_s);
                let influx_ratio = (newbie_count as f64) / self.est_size.max(1.0);
                overlap < self.departure_threshold
                    && (influx_ratio >= (1.0 - self.departure_threshold).min(0.5)
                        && newbie_count >= 2)
            }
            _ => false,
        };

        if is_new_conflu {
            let finalized_transit = self
                .compute_sketch(&self.history, true)
                .or(old_sketch)
                .expect("oldbies non-empty");

            for id in self.newbies.drain() {
                self.oldbies.insert(id);
            }
            self.history = self.oldbies.clone();
            self.est_size = (self.oldbies.len() + 1) as f64;

            SettleOutcome::EnteredNewConflu(finalized_transit)
        } else {
            for id in self.newbies.drain() {
                self.oldbies.insert(id);
                self.history.insert(id);
            }
            self.est_size = self.est_size.max((self.oldbies.len() + 1) as f64);
            SettleOutcome::MergedIntoCurrent
        }
    }

    fn compute_sketch(&self, set: &HashSet<u64>, include_self: bool) -> Option<FracMinHashId> {
        let iter = set
            .iter()
            .copied()
            .chain(include_self.then_some(self.self_id));
        FracMinHashId::from_nodes(iter)
    }
}

/// Per-peer encounter record tracking visit count and last-seen timestamp for LRU eviction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MeetingRecord {
    visits: u8,
    last_visited: u64,
}

/// Bounded-memory encounter table (`NodeId -> ConfluKey -> MeetingRecord`) using
/// visit-frequency weighting, periodic decay, and Least-Recently-Used (LRU) eviction
/// (evicting the `Conflu` longest since its last visit when full).
#[derive(Debug, Clone)]
pub struct MeetingCounts {
    counts: HashMap<u64, HashMap<ConfluKey, MeetingRecord>>,
    total_entries: usize,
    max_entries: usize,
    match_threshold: f64,
}

impl MeetingCounts {
    /// Creates a new [`MeetingCounts`] table bounded to `max_entries` `(peer, Conflu)` records.
    pub fn new(max_entries: usize, match_threshold: f64) -> Self {
        Self {
            counts: HashMap::new(),
            total_entries: 0,
            max_entries: max_entries.max(16),
            match_threshold: match_threshold.clamp(0.1, 0.99),
        }
    }

    /// Records meeting `peer_id` inside `conflu` at timestamp `now`, snapping to an existing
    /// [`ConfluKey`] if symmetric containment meets `match_threshold`, refreshing `last_visited`,
    /// and evicting the Least-Recently-Used entry if over budget.
    pub fn record_meeting(&mut self, now: u64, peer_id: u64, conflu: &FracMinHashId) {
        let candidate_key = TruncatedFmhId::from_sketch(conflu, PrecisionTier::Bits64);

        let target_key = self
            .counts
            .get(&peer_id)
            .and_then(|peer_map| {
                peer_map
                    .keys()
                    .filter_map(|&existing_key| {
                        let sim = existing_key.symmetric_containment(&candidate_key);
                        (sim >= self.match_threshold).then_some((existing_key, sim))
                    })
                    .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
                    .map(|(k, _)| k)
            })
            .unwrap_or(candidate_key);

        let peer_map = self.counts.entry(peer_id).or_default();
        match peer_map.get_mut(&target_key) {
            Some(rec) => {
                rec.visits = rec.visits.saturating_add(1);
                rec.last_visited = rec.last_visited.max(now);
            }
            None => {
                peer_map.insert(
                    target_key,
                    MeetingRecord {
                        visits: 1,
                        last_visited: now,
                    },
                );
                self.total_entries += 1;
            }
        }

        while self.total_entries > self.max_entries {
            if !self.evict_lru() {
                break;
            }
        }
    }

    /// Evicts the `(peer_id, ConfluKey)` entry with the oldest `last_visited` timestamp
    /// (longest time since last visit).
    pub fn evict_lru(&mut self) -> bool {
        let oldest = self
            .counts
            .iter()
            .flat_map(|(&pid, cmap)| {
                cmap.iter()
                    .map(move |(&ck, rec)| (pid, ck, rec.last_visited, rec.visits))
            })
            .min_by_key(|&(_, _, last_visited, visits)| (last_visited, visits));

        let Some((pid, ck, _, _)) = oldest else {
            return false;
        };

        if let Some(cmap) = self.counts.get_mut(&pid) {
            if cmap.remove(&ck).is_some() {
                self.total_entries = self.total_entries.saturating_sub(1);
            }
            if cmap.is_empty() {
                self.counts.remove(&pid);
            }
        }
        true
    }

    /// Periodically decays visit counts for `Conflu`s not visited since `stale_before`,
    /// pruning entries whose visit count reaches `0`.
    pub fn decay_stale(&mut self, stale_before: u64) {
        let mut removed = 0usize;
        self.counts.retain(|_, cmap| {
            cmap.retain(|_, rec| {
                if rec.last_visited < stale_before {
                    rec.visits = rec.visits.saturating_sub(1);
                }
                if rec.visits == 0 {
                    removed += 1;
                    false
                } else {
                    true
                }
            });
            !cmap.is_empty()
        });
        self.total_entries = self.total_entries.saturating_sub(removed);
    }

    /// Migrates any meeting records stored under `old_key` onto `new_key` across all peers.
    pub fn rekey_conflu(&mut self, old_key: ConfluKey, new_key: ConfluKey) {
        if old_key == new_key {
            return;
        }
        for peer_map in self.counts.values_mut() {
            if let Some(old_rec) = peer_map.remove(&old_key) {
                match peer_map.get_mut(&new_key) {
                    Some(existing) => {
                        existing.visits = existing.visits.saturating_add(old_rec.visits);
                        existing.last_visited = existing.last_visited.max(old_rec.last_visited);
                        self.total_entries = self.total_entries.saturating_sub(1);
                    }
                    None => {
                        peer_map.insert(new_key, old_rec);
                    }
                }
            }
        }
    }

    /// Returns repeatable cycle stops `(ConfluKey, revisit_likelihood)` for `peer_id`
    /// restricted to `Conflu`s visited at least `min_visits` times (default `5`).
    pub fn candidate_conflus_for_peer(
        &self,
        peer_id: u64,
        min_visits: u8,
    ) -> Vec<(ConfluKey, f64)> {
        let Some(peer_map) = self.counts.get(&peer_id) else {
            return Vec::new();
        };
        let threshold = min_visits.max(1);

        peer_map
            .iter()
            .filter_map(|(&key, rec)| {
                if rec.visits < threshold {
                    return None;
                }
                let weight = if rec.visits <= 1 {
                    0.5
                } else {
                    ((rec.visits - 1) as f64) / (rec.visits as f64)
                };
                Some((key, weight))
            })
            .collect()
    }

    /// Estimates the direct probability of encountering destination `peer_id` at `conflu_key`,
    /// scaling smoothly with observed visits (`visits / (visits + 1)`) plus FracMinHash fallback.
    pub fn meeting_likelihood(&self, peer_id: u64, conflu_key: &ConfluKey) -> f64 {
        let empirical = self
            .counts
            .get(&peer_id)
            .map(|peer_map| {
                peer_map
                    .iter()
                    .map(|(stored_key, rec)| {
                        let freq = (rec.visits as f64) / ((rec.visits as f64) + 1.0);
                        freq * stored_key.symmetric_containment(conflu_key)
                    })
                    .fold(0.0_f64, f64::max)
            })
            .unwrap_or(0.0);

        let sketch = conflu_key.rehydrate();
        let membership = match sketch.contains_node(peer_id) {
            Some(true) => 0.5,
            Some(false) => 0.0,
            None => (1.0 / sketch.estimated_cardinality().max(1.0)) * 0.25,
        };

        empirical.max(membership)
    }

    /// Total number of `(peer_id, ConfluKey)` entries currently stored.
    pub fn total_entries(&self) -> usize {
        self.total_entries
    }
}
/// Bounded-memory table tracking EMA-smoothed aggregate free buffer capacity (`f64` bytes)
/// available across the `Rama Drove` at each `Conflu` (`ConfluKey -> est_free_bytes`).
///
/// When `entries.len() > max_entries`, evicts the `ConfluKey` with the **lowest**
/// `est_free_bytes` so routing retains knowledge of the most spacious holding `Conflu`s.
#[derive(Debug, Clone)]
pub struct ConfluCapacityTable {
    entries: HashMap<ConfluKey, f64>,
    max_entries: usize,
    match_threshold: f64,
}

impl ConfluCapacityTable {
    /// Creates a new [`ConfluCapacityTable`] bounded to `max_entries` `Conflu` records.
    pub fn new(max_entries: usize, match_threshold: f64) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries: max_entries.max(16),
            match_threshold: match_threshold.clamp(0.1, 0.99),
        }
    }

    /// Records the summed free capacity (`total_free_bytes`) observed across all members
    /// upon finalizing a `Conflu` epoch, snapping to an existing canonical `ConfluKey` if
    /// symmetric containment meets `match_threshold`, and evicting the lowest-capacity
    /// `Conflu` if over budget.
    pub fn record_conflu_capacity(&mut self, conflu: &ConfluKey, total_free_bytes: usize) {
        let obs = total_free_bytes as f64;
        let target_key = self
            .entries
            .keys()
            .filter_map(|&k| {
                let sim = k.symmetric_containment(conflu);
                (sim >= self.match_threshold).then_some((k, sim))
            })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
            .map(|(k, _)| k)
            .unwrap_or(*conflu);

        match self.entries.get_mut(&target_key) {
            Some(est) => {
                *est = *est + EDGE_EMA_ALPHA * (obs - *est);
            }
            None => {
                self.entries.insert(target_key, obs);
            }
        }

        while self.entries.len() > self.max_entries {
            if !self.evict_lowest() {
                break;
            }
        }
    }

    /// Migrates any capacity record stored under `old_key` onto `new_key`.
    pub fn rekey_conflu(&mut self, old_key: ConfluKey, new_key: ConfluKey) {
        if old_key == new_key {
            return;
        }
        if let Some(old_cap) = self.entries.remove(&old_key) {
            self.entries
                .entry(new_key)
                .and_modify(|cur| *cur = *cur + EDGE_EMA_ALPHA * (old_cap - *cur))
                .or_insert(old_cap);
        }
    }

    /// Evicts the `ConfluKey` entry with the lowest estimated free capacity.
    fn evict_lowest(&mut self) -> bool {
        let min_key = self
            .entries
            .iter()
            .min_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(Ordering::Equal))
            .map(|(&k, _)| k);

        if let Some(k) = min_key {
            self.entries.remove(&k);
            true
        } else {
            false
        }
    }

    /// Returns the estimated aggregate free bytes at `conflu` if known.
    pub fn estimated_free_bytes(&self, conflu: &ConfluKey) -> Option<f64> {
        self.entries
            .iter()
            .filter_map(|(k, &free)| {
                let sim = k.symmetric_containment(conflu);
                (sim >= self.match_threshold).then_some((free, sim))
            })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
            .map(|(free, _)| free)
    }

    /// Estimates the probability in `[0.0, 1.0]` that `conflu`'s `Rama Drove` can accept
    /// a handoff of `size_bytes` and hold it until the destination arrives.
    ///
    /// Returns `1.0` when no capacity observations exist yet for `conflu` (optimistic prior).
    pub fn handoff_and_hold_prob(&self, conflu: &ConfluKey, size_bytes: usize) -> f64 {
        let Some(est_free) = self.estimated_free_bytes(conflu) else {
            return 1.0;
        };

        let req = size_bytes as f64;
        if est_free < req {
            return 0.0;
        }

        let headroom = ((est_free - req) / (2.0 * req.max(1.0))).clamp(0.0, 1.0);
        (0.25 + 0.75 * headroom).clamp(0.0, 1.0)
    }
}

/// Max-heap entry used by Dijkstra's Shortest-Path Tree initialization over product likelihoods.
#[derive(Debug, Clone, Copy, PartialEq)]
struct HeapEntry {
    prob: f64,
    node: ConfluKey,
}

impl Eq for HeapEntry {}

impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.prob
            .partial_cmp(&other.prob)
            .unwrap_or(Ordering::Equal)
    }
}

impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Directed contact graph of `Conflu` transitions learned from local movements and
/// backward-matched pheromone trails, paired with 4-bit freshness `Conflu` drift tracking
/// and aggregate [`ConfluCapacityTable`] estimates.
#[derive(Debug, Clone)]
pub struct ConfluGraph {
    /// Directed edge weights: `from_conflu -> (to_conflu -> transition_likelihood)`.
    edges: HashMap<ConfluKey, HashMap<ConfluKey, f64>>,
    /// Living in-memory sketches keyed by canonical `ConfluKey` for 4-bit freshness drift.
    living_sketches: HashMap<ConfluKey, FracMinHashId>,
    /// Bounded table of observed aggregate free buffer bytes per `Conflu`.
    pub capacities: ConfluCapacityTable,
    /// Minimum symmetric containment required to snap a `Conflu` onto an existing graph vertex.
    match_threshold: f64,
}

impl ConfluGraph {
    /// Creates an empty [`ConfluGraph`] with `match_threshold` and bounded `max_capacity_entries`.
    pub fn new(match_threshold: f64, max_capacity_entries: usize) -> Self {
        let thresh = match_threshold.clamp(0.1, 0.99);
        Self {
            edges: HashMap::new(),
            living_sketches: HashMap::new(),
            capacities: ConfluCapacityTable::new(max_capacity_entries, thresh),
            match_threshold: thresh,
        }
    }

    /// Resolves a [`FracMinHashId`] against existing graph vertices, evolving the matched
    /// vertex's living sketch via 4-bit [`FracMinHashId::decayed_union`] and migrating graph
    /// edges/capacities if the canonical `Bits64` key shifts.
    pub fn observe_and_resolve_sketch(
        &mut self,
        sketch: &FracMinHashId,
        meetings: &mut MeetingCounts,
    ) -> ConfluKey {
        let candidate = TruncatedFmhId::from_sketch(sketch, PrecisionTier::Bits64);
        let matched = self
            .all_keys()
            .into_iter()
            .filter_map(|k| {
                let sim = k.symmetric_containment(&candidate);
                (sim >= self.match_threshold).then_some((k, sim))
            })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
            .map(|(k, _)| k);

        match matched {
            Some(old_key) => {
                let mut living = self
                    .living_sketches
                    .remove(&old_key)
                    .unwrap_or_else(|| old_key.rehydrate());
                living.decayed_union(sketch);

                let new_key = if old_key.tier == PrecisionTier::Bits64 {
                    TruncatedFmhId::from_sketch(&living, PrecisionTier::Bits64)
                } else {
                    old_key
                };

                if new_key != old_key {
                    self.rekey_vertex(old_key, new_key, meetings);
                }
                self.living_sketches.insert(new_key, living);
                new_key
            }
            None => {
                self.edges.entry(candidate).or_default();
                self.living_sketches.insert(candidate, sketch.clone());
                candidate
            }
        }
    }

    /// Resolves a [`FracMinHashId`] to an existing canonical [`ConfluKey`] (`Bits64`) in the
    /// graph without mutating living sketch freshness, or inserts a new `Bits64` key.
    pub fn resolve_or_insert_key(&mut self, sketch: &FracMinHashId) -> ConfluKey {
        let candidate = TruncatedFmhId::from_sketch(sketch, PrecisionTier::Bits64);
        self.resolve_or_insert_truncated(&candidate)
    }

    /// Resolves a wire-quantized [`TruncatedFmhId`] (at any precision tier) against existing
    /// graph vertices, inserting `query` at its observed [`PrecisionTier`] if none matches.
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

    /// Migrates all outgoing edges, incoming edges, capacity records, and meeting tickets
    /// from `old_key` onto `new_key` after `Conflu` membership drift.
    pub fn rekey_vertex(
        &mut self,
        old_key: ConfluKey,
        new_key: ConfluKey,
        meetings: &mut MeetingCounts,
    ) {
        if old_key == new_key {
            return;
        }

        if let Some(old_dsts) = self.edges.remove(&old_key) {
            let new_dsts = self.edges.entry(new_key).or_default();
            for (dst, w) in old_dsts {
                if dst == new_key {
                    continue;
                }
                new_dsts
                    .entry(dst)
                    .and_modify(|cur| *cur = cur.max(w))
                    .or_insert(w);
            }
        }

        for (&src, dsts) in self.edges.iter_mut() {
            if let Some(w) = dsts.remove(&old_key) {
                if src != new_key {
                    dsts.entry(new_key)
                        .and_modify(|cur| *cur = cur.max(w))
                        .or_insert(w);
                }
            }
        }

        self.capacities.rekey_conflu(old_key, new_key);
        meetings.rekey_conflu(old_key, new_key);
    }

    /// Reinforces a directed transition `from -> to` using an exponential moving average (EMA).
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
                    (sim >= self.match_threshold).then_some((cand_key, sim))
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

    /// Returns all unique [`ConfluKey`] vertices currently present in the graph.
    pub fn all_keys(&self) -> HashSet<ConfluKey> {
        let mut keys = HashSet::new();
        for (&src, dsts) in &self.edges {
            keys.insert(src);
            keys.extend(dsts.keys().copied());
        }
        keys
    }

    /// Selects the highest-centrality `Rama Hub` `ConfluKey` (maximizing outgoing transition
    /// weight × free holding capacity) for routing bundles whose destination has no known route.
    pub fn best_rama_hub(&self, size_bytes: usize) -> Option<ConfluKey> {
        self.all_keys()
            .into_iter()
            .filter_map(|k| {
                let out_weight: f64 = self.outgoing_neighbors(k).into_iter().map(|(_, w)| w).sum();
                let hold_prob = self.capacities.handoff_and_hold_prob(&k, size_bytes);
                let hub_score = out_weight * hold_prob;
                (hub_score > 0.0).then_some((k, hub_score))
            })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
            .map(|(k, _)| k)
    }

    /// Computes the combined likelihood that `dst_id` meets each known `Conflu` in the graph
    /// AND that the `Conflu`'s `Rama Drove` has sufficient free buffer capacity to hold a bundle
    /// of `size_bytes` until `dst_id` arrives.
    pub fn score_target_conflus(
        &self,
        dst_id: u64,
        size_bytes: usize,
        meetings: &MeetingCounts,
        min_likelihood: f64,
    ) -> HashMap<ConfluKey, f64> {
        let mut scores = HashMap::new();
        let dst_q = FracMinHashId::from_nodes([dst_id])
            .map(|s| TruncatedFmhId::from_sketch(&s, PrecisionTier::Bits64));

        for key in self.all_keys() {
            let direct = match dst_q {
                Some(dq) if dq.containment(&key) >= 0.99 => 1.0,
                _ => {
                    let sketch = key.rehydrate();
                    if sketch.len() < key.tier.slot_count() {
                        0.0
                    } else {
                        1.0 / sketch.estimated_cardinality().max(1.0)
                    }
                }
            };
            let empirical = meetings.meeting_likelihood(dst_id, &key);
            let meet_prob = direct.max(empirical);
            let hold_prob = self.capacities.handoff_and_hold_prob(&key, size_bytes);

            let combined = (meet_prob * hold_prob).clamp(0.0, 1.0);
            if combined >= min_likelihood {
                scores.insert(key, combined);
            }
        }

        scores
    }

    /// Computes the probability of a bundle starting at `root` reaching every other `Conflu`
    /// using Shortest-Path Tree (SPT) initialization followed by damped Belief Propagation
    /// across non-SPT edges.
    pub fn compute_reachability_from(
        &self,
        root: ConfluKey,
        cfg: &RwrrConfig,
    ) -> HashMap<ConfluKey, f64> {
        let mut init_val: HashMap<ConfluKey, f64> = HashMap::new();
        let mut spt_parent: HashMap<ConfluKey, ConfluKey> = HashMap::new();
        let mut heap = BinaryHeap::new();

        init_val.insert(root, 1.0);
        heap.push(HeapEntry {
            prob: 1.0,
            node: root,
        });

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

    /// Evaluates a local node's own delivery score for `dst_id` across its active or personal
    /// cycle `Conflu`s (falling back to [`Self::best_rama_hub`] when no route to `dst_id` is known).
    pub fn evaluate_self_score(
        &mut self,
        node_id: u64,
        active_conflu: Option<&FracMinHashId>,
        dst_id: u64,
        size_bytes: usize,
        meetings: &MeetingCounts,
        cfg: &RwrrConfig,
    ) -> (f64, Option<ConfluKey>) {
        let mut target_scores =
            self.score_target_conflus(dst_id, size_bytes, meetings, cfg.min_target_likelihood);
        if target_scores.is_empty() {
            if let Some(hub) = self.best_rama_hub(size_bytes) {
                target_scores.insert(hub, cfg.min_target_likelihood);
            } else {
                return (0.0, None);
            }
        }

        let mut entry_conflus: Vec<(ConfluKey, f64)> = Vec::new();
        if let Some(curr) = active_conflu {
            let k = self.resolve_or_insert_key(curr);
            entry_conflus.push((k, 1.0));
        }
        for (hist_key, weight) in meetings.candidate_conflus_for_peer(node_id, cfg.min_cycle_visits)
        {
            let k = self.resolve_or_insert_truncated(&hist_key);
            entry_conflus.push((k, weight));
        }

        let mut best_score = 0.0;
        let mut best_target = None;

        for (entry_key, entry_prob) in entry_conflus {
            let reachability = self.compute_reachability_from(entry_key, cfg);
            for (&target_key, &dst_meet_prob) in &target_scores {
                let msg_reach = reachability.get(&target_key).copied().unwrap_or(0.0);
                let total = entry_prob * msg_reach * dst_meet_prob;
                if total > best_score {
                    best_score = total;
                    best_target = Some(target_key);
                }
            }
        }

        (best_score, best_target)
    }

    /// Evaluates a remote mule's cooperative [`TrajectoryBid`] when a carrier advertises its
    /// top upcoming `Conflu` meeting points `[(Y_i, p_carrier(Y_i))]` over LoRa.
    ///
    /// Models the bidding mule itself as a physical bridge connecting any intersecting handoff
    /// spot `Y_i` to all `Conflu`s in the bidder's own movement cycle (`bidder_conflus`), then
    /// evaluates downstream SPT + Belief Propagation reachability toward `dst_id` (or the best
    /// [`Self::best_rama_hub`] if `dst_id` has no known route yet).
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_trajectory_bid(
        &mut self,
        bidder_id: u64,
        bidder_active_conflu: Option<&FracMinHashId>,
        carrier_handoff_conflus: &[(TruncatedFmhId, f64)],
        dst_id: u64,
        size_bytes: usize,
        capacity_slots: u16,
        meetings: &MeetingCounts,
        cfg: &RwrrConfig,
    ) -> TrajectoryBid {
        let mut target_scores =
            self.score_target_conflus(dst_id, size_bytes, meetings, cfg.min_target_likelihood);

        if target_scores.is_empty() {
            if let Some(hub) = self.best_rama_hub(size_bytes) {
                target_scores.insert(hub, cfg.min_target_likelihood);
            }
        }

        if target_scores.is_empty() || carrier_handoff_conflus.is_empty() || capacity_slots == 0 {
            return TrajectoryBid {
                peer_id: bidder_id,
                score: 0.0,
                handoff_conflu: None,
                target_conflu: None,
                capacity_slots: 0,
            };
        }

        let mut bidder_conflus: Vec<(ConfluKey, f64)> = Vec::new();
        println!(
            "[eval_traj_bid bidder={bidder_id} dst={dst_id}] target_scores={target_scores:?}, bidder_conflus={bidder_conflus:?}, carrier_handoffs={carrier_handoff_conflus:?}"
        );
        if let Some(curr) = bidder_active_conflu {
            let k = self.resolve_or_insert_key(curr);
            bidder_conflus.push((k, 1.0));
        }
        for (hist_key, weight) in
            meetings.candidate_conflus_for_peer(bidder_id, cfg.min_cycle_visits)
        {
            let k = self.resolve_or_insert_truncated(&hist_key);
            bidder_conflus.push((k, weight));
        }

        let mut best_score = 0.0;
        let mut best_handoff = None;
        let mut best_target = None;

        for &(carrier_y, carrier_prob) in carrier_handoff_conflus {
            if carrier_prob <= 0.0 {
                continue;
            }
            let y_key = self.resolve_or_insert_truncated(&carrier_y);

            let bidder_y_prob = bidder_conflus
                .iter()
                .map(|(b_key, b_weight)| {
                    let sim = b_key.symmetric_containment(&carrier_y);
                    if sim >= cfg.match_threshold {
                        b_weight * sim
                    } else {
                        0.0
                    }
                })
                .fold(0.0_f64, f64::max);

            if bidder_y_prob <= 0.0 {
                continue;
            }

            // The bidder itself bridges `Y` to every `Conflu` in its personal cycle
            // (`bidder_conflus`), and SPT + Belief Propagation propagates onward from each.
            let mut cycle_roots: Vec<(ConfluKey, f64)> = vec![(y_key, 1.0)];
            for &(b_key, b_weight) in &bidder_conflus {
                if b_key != y_key && b_weight > 0.0 {
                    cycle_roots.push((b_key, b_weight));
                }
            }

            for (root_key, cycle_bridge_prob) in cycle_roots {
                let reachability = self.compute_reachability_from(root_key, cfg);

                for (&target_key, &dst_meet_prob) in &target_scores {
                    let msg_reach = reachability.get(&target_key).copied().unwrap_or(0.0);
                    let total = carrier_prob
                        * bidder_y_prob
                        * cycle_bridge_prob
                        * msg_reach
                        * dst_meet_prob;

                    if total > best_score {
                        best_score = total;
                        best_handoff = Some(y_key);
                        best_target = Some(target_key);
                    }
                }
            }
        }

        TrajectoryBid {
            peer_id: bidder_id,
            score: best_score,
            handoff_conflu: best_handoff,
            target_conflu: best_target,
            capacity_slots,
        }
    }
}
