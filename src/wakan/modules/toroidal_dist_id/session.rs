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

/// Tracks active and historical peers with a self-calibrating sliding-window `newbies`
/// debounce buffer (zero manual timeout configuration required).
#[derive(Debug, Clone)]
pub struct ConfluSession {
    self_point: Point2D,
    /// Established members currently present in the Conflu / travel party.
    oldbies: HashMap<u64, Point2D>,
    /// All unique members seen during the current Conflu epoch (for leave detection).
    history: HashMap<u64, Point2D>,
    /// Newly arrived peers waiting for the adaptive arrival window to settle.
    newbies: HashMap<u64, Point2D>,
    /// Estimated total size of the current Conflu / travel party.
    est_size: f64,

    // --- Self-calibrating arrival window state ---
    min_newbies_for_timeout: usize,
    timeout_multiplier: f64,
    last_join_time: Option<u64>,
    wave_delta_sum: u64,
    wave_delta_count: u64,
    baseline_delta: Option<f64>,

    /// Likelihood threshold for departure and new-Conflu detection.
    departure_threshold: f64,
}

impl ConfluSession {
    pub fn new(
        self_point: Point2D,
        min_newbies_for_timeout: usize,
        departure_threshold: f64,
    ) -> Self {
        Self {
            self_point,
            oldbies: HashMap::new(),
            history: HashMap::new(),
            newbies: HashMap::new(),
            est_size: 1.0,
            min_newbies_for_timeout: min_newbies_for_timeout.max(2),
            timeout_multiplier: 2.5,
            last_join_time: None,
            wave_delta_sum: 0,
            wave_delta_count: 0,
            baseline_delta: None,
            departure_threshold: departure_threshold.clamp(1e-4, 0.99),
        }
    }

    /// Records a peer joining at `now`, updating the wave's average inter-arrival interval.
    pub fn peer_join(&mut self, now: u64, peer_id: u64, peer_point: Point2D) {
        if self.oldbies.contains_key(&peer_id) || self.newbies.contains_key(&peer_id) {
            return;
        }

        if let Some(prev_t) = self.last_join_time {
            let dt = now.saturating_sub(prev_t);
            self.wave_delta_sum = self.wave_delta_sum.saturating_add(dt);
            self.wave_delta_count += 1;
        }

        self.newbies.insert(peer_id, peer_point);
        self.last_join_time = Some(now);
    }

    /// Computes the active adaptive timeout for the current `newbies` wave,
    /// or returns `None` if fewer than `N` newbies have arrived so far.
    pub fn current_adaptive_timeout(&self) -> Option<u64> {
        if self.newbies.len() < self.min_newbies_for_timeout {
            return None;
        }

        let wave_avg = if self.wave_delta_count > 0 {
            (self.wave_delta_sum as f64) / (self.wave_delta_count as f64)
        } else {
            0.0
        };

        let effective_avg = match self.baseline_delta {
            Some(prev) => 0.7 * wave_avg + 0.3 * prev,
            None => wave_avg,
        };

        Some((effective_avg * self.timeout_multiplier).ceil().max(1.0) as u64)
    }

    /// Evaluates settled `newbies` once `now - last_join_time >= current_adaptive_timeout()`.
    pub fn tick(&mut self, now: u64) -> SettleOutcome {
        let Some(t) = self.last_join_time else {
            return SettleOutcome::NoChange;
        };
        let Some(to) = self.current_adaptive_timeout() else {
            return SettleOutcome::NoChange;
        };
        if now.saturating_sub(t) < to {
            return SettleOutcome::NoChange;
        }

        if self.wave_delta_count > 0 {
            let wave_avg = (self.wave_delta_sum as f64) / (self.wave_delta_count as f64);
            self.baseline_delta = Some(match self.baseline_delta {
                Some(prev) => 0.5 * prev + 0.5 * wave_avg,
                None => wave_avg,
            });
        }

        self.last_join_time = None;
        self.wave_delta_sum = 0;
        self.wave_delta_count = 0;

        self.flush_settled_newbies()
    }

    /// Handles a peer disconnecting and checks whether the local node left the `Conflu`.
    pub fn peer_leave(&mut self, peer_id: u64) -> LeaveOutcome {
        // If they left before the newbies window settled, remove silently
        if self.newbies.remove(&peer_id).is_some() {
            if self.newbies.is_empty() {
                self.last_join_time = None;
                self.wave_delta_sum = 0;
                self.wave_delta_count = 0;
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
                // Co-traveler(s) joined as we left the old Conflu: promote them to the new session
                self.oldbies = std::mem::take(&mut self.newbies);
                self.history = self.oldbies.clone();
                self.est_size = (self.oldbies.len() + 1) as f64;
                self.last_join_time = None;
                self.wave_delta_sum = 0;
                self.wave_delta_count = 0;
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
    pub fn expected_members_in(&self, candidate_conflu: &ToroidalDist2D) -> f64 {
        let likelihood = self.dist.sample_likelihood(candidate_conflu);
        let cover = self.dist.member_capture_probability(candidate_conflu);
        self.est_size * cover * likelihood.sqrt()
    }
}
