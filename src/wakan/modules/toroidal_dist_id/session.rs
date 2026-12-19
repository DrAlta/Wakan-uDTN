use std::collections::HashMap;

use super::dist::{Point2D, ToroidalDist2D};

/// Outcome of flushing settled `newbies` after the adaptive arrival window expires.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SettleOutcome {
    /// No pending newbies to process.
    NoChange,
    /// Initial Conflu formed from a solo state, or newbies merged into the existing party.
    MergedIntoCurrent,
    /// Newbies represent a distinct or larger gathering: emits the finalized transit
    /// `ConfluId` of `oldbies` and transitions the session into the new `Conflu`.
    EnteredNewConflu(ToroidalDist2D),
}

/// Outcome of a peer disconnecting from the current `ConfluSession`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LeaveOutcome {
    /// The disconnected peer left the meeting spot; we are still in the same `Conflu`.
    PeerDeparted,
    /// We left the meeting spot behind; emits the finalized `ConfluId` of the departed spot
    /// and starts a fresh session with any remaining co-travelers.
    SelfDeparted(ToroidalDist2D),
    /// The last peer disconnected and our neighborhood is now empty; emits finalized `ConfluId`.
    SessionEnded(ToroidalDist2D),
}

/// Tracks active and historical peers with a self-calibrating Welford `newbies`
/// debounce window (zero manual timeout constants required).
#[derive(Debug, Clone)]
pub struct ConfluSession {
    self_point: Point2D,
    /// Established members currently present in the Conflu / travel party.
    oldbies: HashMap<u64, Point2D>,
    /// All unique members seen during the current Conflu epoch (for leave detection).
    history: HashMap<u64, Point2D>,
    /// Newly arrived peers in the active arrival wave.
    newbies: HashMap<u64, Point2D>,
    /// Estimated total size of the current Conflu / travel party.
    est_size: f64,

    // --- Welford online inter-arrival statistics (seeded with count = 1 so mean + 1 SD == beacon_interval) ---
    heartbeat_interval: f64,
    last_join_time: Option<u64>,
    delta_count: u64,
    delta_mean: f64,
    delta_m2: f64,

    /// Outcome produced if a late `peer_join` flushed an expired wave before `tick()`.
    deferred_outcome: Option<SettleOutcome>,

    /// Likelihood cutoff for Conflu departure & arrival splits.
    departure_threshold: f64,
}

impl ConfluSession {
    /// Creates a zero-config `ConfluSession` where Welford's state starts with `count = 1`
    /// such that `mean + 1 SD == beacon_interval`.
    pub fn new(self_point: Point2D, beacon_interval: u64, departure_threshold: f64) -> Self {
        let hb = (beacon_interval.max(1)) as f64;
        let init_mean = 0.5 * hb;
        let init_sd = 0.5 * hb;

        Self {
            self_point,
            oldbies: HashMap::new(),
            history: HashMap::new(),
            newbies: HashMap::new(),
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

    /// Returns `(mean, sd)` directly from Welford's state (always available since `delta_count >= 1`).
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

    /// Returns `true` if `dt` is within 1 standard deviation above the mean (`dt <= mean + sd`).
    #[inline]
    fn within_one_sd(dt: f64, mean: f64, sd: f64) -> bool {
        dt <= mean + sd
    }

    pub fn peer_join(&mut self, now: u64, peer_id: u64, peer_point: Point2D) {
        if self.oldbies.contains_key(&peer_id) || self.newbies.contains_key(&peer_id) {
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

        self.newbies.insert(peer_id, peer_point);
        self.last_join_time = Some(now);
    }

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

    /// Handles a peer disconnecting and checks whether the local node left the `Conflu`.
    pub fn peer_leave(&mut self, peer_id: u64) -> LeaveOutcome {
        if self.newbies.remove(&peer_id).is_some() {
            if self.newbies.is_empty() {
                self.reset_wave_stats();
            }
            return LeaveOutcome::PeerDeparted;
        }

        self.oldbies.remove(&peer_id);

        if self.history.is_empty() {
            return LeaveOutcome::PeerDeparted;
        }

        let hist_dist = self.compute_dist(&self.history, true);

        if self.oldbies.is_empty() {
            if !self.newbies.is_empty() {
                self.oldbies = std::mem::take(&mut self.newbies);
                self.history = self.oldbies.clone();
                self.est_size = (self.oldbies.len() + 1) as f64;
                self.reset_wave_stats();
                return match hist_dist {
                    Some(id) => LeaveOutcome::SelfDeparted(id),
                    None => LeaveOutcome::PeerDeparted,
                };
            }

            self.history.clear();
            self.est_size = 1.0;
            return match hist_dist {
                Some(id) => LeaveOutcome::SessionEnded(id),
                None => LeaveOutcome::PeerDeparted,
            };
        }

        let curr_dist = self.compute_dist(&self.oldbies, true);

        if let (Some(hist), Some(curr)) = (hist_dist, curr_dist) {
            if hist.sample_likelihood(&curr) < self.departure_threshold {
                self.history = self.oldbies.clone();
                self.est_size = (self.oldbies.len() + 1) as f64;
                return LeaveOutcome::SelfDeparted(hist);
            }
        }

        LeaveOutcome::PeerDeparted
    }

    pub fn current_peer_count(&self) -> usize {
        self.oldbies.len()
    }

    pub fn historical_peer_count(&self) -> usize {
        self.history.len()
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

        let old_dist = self.compute_dist(&self.oldbies, true);
        let new_dist = self.compute_dist(&self.newbies, false);
        let newbie_count = self.newbies.len();

        let is_new_conflu = match (old_dist, new_dist) {
            (Some(old_d), Some(new_d)) => {
                let likelihood = old_d.sample_likelihood(&new_d);
                let size_surge = (newbie_count as f64) > self.est_size;
                likelihood < self.departure_threshold || (size_surge && likelihood < 0.5)
            }
            _ => false,
        };

        if is_new_conflu {
            let finalized_transit = self
                .compute_dist(&self.history, true)
                .or(old_dist)
                .expect("oldbies non-empty");

            for (id, pt) in self.newbies.drain() {
                self.oldbies.insert(id, pt);
            }
            self.history = self.oldbies.clone();
            self.est_size = (self.oldbies.len() + 1) as f64;

            SettleOutcome::EnteredNewConflu(finalized_transit)
        } else {
            if let (Some(old_d), Some(new_d)) = (old_dist, new_dist) {
                let p_cover = old_d.member_capture_probability(&new_d);
                let implied = (newbie_count as f64 / p_cover).max(newbie_count as f64);
                self.est_size = (0.7 * self.est_size + 0.3 * implied)
                    .max((self.oldbies.len() + newbie_count + 1) as f64);
            }

            for (id, pt) in self.newbies.drain() {
                self.oldbies.insert(id, pt);
                self.history.insert(id, pt);
            }
            SettleOutcome::MergedIntoCurrent
        }
    }

    fn compute_dist(
        &self,
        map: &HashMap<u64, Point2D>,
        include_self: bool,
    ) -> Option<ToroidalDist2D> {
        let mut pts = Vec::with_capacity(map.len() + usize::from(include_self));
        if include_self {
            pts.push(self.self_point);
        }
        pts.extend(map.values().copied());
        let anchor = if include_self {
            Some(self.self_point)
        } else {
            None
        };
        ToroidalDist2D::from_points(&pts, anchor)
    }
}

/// Tracks a pub/sub topic's subscriber community (`CliqueId`) and estimated member count.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CliqueState {
    pub dist: ToroidalDist2D,
    pub est_size: f64,
}

impl CliqueState {
    pub fn new(initial_dist: ToroidalDist2D, initial_k: usize) -> Self {
        Self {
            dist: initial_dist,
            est_size: (initial_k.max(1)) as f64,
        }
    }

    pub fn observe(&mut self, sample: &ToroidalDist2D, k: usize) {
        if k == 0 {
            return;
        }

        let memory_cap = (2.0 * self.est_size).max(2.0);

        if k == 1 {
            let preserved = ToroidalDist2D {
                mean: sample.mean,
                sd: self.dist.sd,
            };
            self.dist.merge_sample(&preserved, 1, memory_cap);
            return;
        }
        let p_cover = self.dist.member_capture_probability(sample);
        let k_f = k as f64;
        let implied_size = (k_f / p_cover).max(k_f);
        let beta = (k_f * p_cover) / (k_f * p_cover + memory_cap);
        self.est_size = ((1.0 - beta) * self.est_size + beta * implied_size).max(1.0);
        let updated_cap = (2.0 * self.est_size).max(2.0);
        self.dist.merge_sample(sample, k, updated_cap);
    }

    /// Predicts how many subscribers of this clique are likely present in `candidate_conflu`.
    ///
    /// Measures what fraction of this clique's footprint falls inside `candidate_conflu`
    /// (`candidate_conflu.member_capture_probability(&self.dist)`), accounting for both
    /// spatial overlap and center alignment even when `candidate_conflu` is a larger crowd
    /// containing non-subscriber bystanders.
    pub fn expected_members_in(&self, candidate_conflu: &ToroidalDist2D) -> f64 {
        let capture = candidate_conflu.member_capture_probability(&self.dist);
        let overlap = self.dist.similarity(candidate_conflu);
        self.est_size * capture * overlap.sqrt()
    }
    /// Probability in `[0.0, 1.0]` that *at least one* subscriber of this clique is present
    /// in `candidate_conflu` (enough to seed gossip across the rest of the clique).
    pub fn prob_at_least_one_in(
        &self,
        candidate_conflu: &ToroidalDist2D,
        path_likelihood: f64,
    ) -> f64 {
        let capture = candidate_conflu.member_capture_probability(&self.dist);
        let overlap = self.dist.similarity(candidate_conflu);
        let p_single = (capture * overlap.sqrt() * path_likelihood).clamp(0.0, 1.0);
        1.0 - (1.0 - p_single).powf(self.est_size.max(1.0))
    }
}
