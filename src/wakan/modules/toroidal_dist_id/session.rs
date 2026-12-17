use std::collections::HashMap;

use super::{Point2D, ToroidalDist2D};

/// Tracks a pub/sub topic's subscriber community (`CliqueId`) and estimated member count.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CliqueState {
    /// Statistical footprint of the subscriber community on the repeating 2D plane.
    pub dist: ToroidalDist2D,
    /// Capture-recapture moving estimate of total subscriber count.
    pub est_size: f64,
}

impl CliqueState {
    /// Creates a new `CliqueState` from an initial observation of `k` subscribers.
    pub fn new(initial_dist: ToroidalDist2D, initial_k: usize) -> Self {
        Self {
            dist: initial_dist,
            est_size: (initial_k.max(1)) as f64,
        }
    }

    /// Updates both `est_size` and `dist` upon leaving a `Conflu` where `k` subscribers
    /// were observed, weighting decay and size inference by sample capture coverage.
    pub fn observe(&mut self, sample: &ToroidalDist2D, k: usize) {
        if k == 0 {
            return;
        }

        let memory_cap = (2.0 * self.est_size).max(2.0);

        if k == 1 {
            // Single node has zero internal spread; shift mean slightly without collapsing SD
            let preserved = ToroidalDist2D {
                mean: sample.mean,
                sd: self.dist.sd,
            };
            self.dist.merge_sample(&preserved, 1, memory_cap);
            return;
        }

        // Capture-recapture size inference using 2D Gaussian coverage probability
        let p_cover = self.dist.member_capture_probability(sample);
        let k_f = k as f64;
        let implied_size = (k_f / p_cover).max(k_f);

        let beta = (k_f * p_cover) / (k_f * p_cover + memory_cap);
        self.est_size = ((1.0 - beta) * self.est_size + beta * implied_size).max(1.0);

        let updated_cap = (2.0 * self.est_size).max(2.0);
        self.dist.merge_sample(sample, k, updated_cap);
    }

    /// Predicts how many subscribers of this clique are likely present in `candidate_conflu`.
    pub fn expected_members_in(&self, candidate_conflu: &ToroidalDist2D) -> f64 {
        let likelihood = self.dist.sample_likelihood(candidate_conflu);
        let cover = self.dist.member_capture_probability(candidate_conflu);
        self.est_size * cover * likelihood.sqrt()
    }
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

/// Tracks active and historical peers in the current topological meeting spot (`Conflu`).
///
/// - **On `peer_join`:** Expands both `current` and `history` (same meeting spot by definition).
/// - **On `peer_leave`:** Tests `history.sample_likelihood(&current)` to distinguish a single
///   peer leaving from the local node departing the `Conflu`.
#[derive(Debug, Clone)]
pub struct ConfluSession {
    self_point: Point2D,
    current: HashMap<u64, Point2D>,
    history: HashMap<u64, Point2D>,
    departure_threshold: f64,
}

impl ConfluSession {
    /// Creates a new `ConfluSession` anchored at `self_point` with a likelihood threshold
    /// (typically `0.10..0.25`) below which a disconnect triggers `SelfDeparted`.
    pub fn new(self_point: Point2D, departure_threshold: f64) -> Self {
        Self {
            self_point,
            current: HashMap::new(),
            history: HashMap::new(),
            departure_threshold: departure_threshold.clamp(1e-4, 0.99),
        }
    }

    /// Records a peer joining the connected neighborhood.
    pub fn peer_join(&mut self, peer_id: u64, peer_point: Point2D) {
        self.current.insert(peer_id, peer_point);
        self.history.insert(peer_id, peer_point);
    }

    /// Records a peer leaving and evaluates whether the local node has departed the `Conflu`.
    pub fn peer_leave(&mut self, peer_id: u64) -> LeaveOutcome {
        self.current.remove(&peer_id);

        if self.history.is_empty() {
            return LeaveOutcome::PeerDeparted;
        }

        let hist_dist = self.compute_dist(&self.history);

        if self.current.is_empty() {
            self.history.clear();
            return match hist_dist {
                Some(id) => LeaveOutcome::SessionEnded(id),
                None => LeaveOutcome::PeerDeparted,
            };
        }

        let curr_dist = self.compute_dist(&self.current);

        if let (Some(hist), Some(curr)) = (hist_dist, curr_dist) {
            let likelihood = hist.sample_likelihood(&curr);
            if likelihood < self.departure_threshold {
                // Current peers are no longer a representative sample of the session history:
                // finalize the old ConfluId and start a new session with `current`.
                self.history = self.current.clone();
                return LeaveOutcome::SelfDeparted(hist);
            }
        }

        LeaveOutcome::PeerDeparted
    }

    /// Returns the number of currently connected peers (excluding self).
    pub fn current_peer_count(&self) -> usize {
        self.current.len()
    }

    /// Returns the total unique peers observed in the current `Conflu` session (excluding self).
    pub fn historical_peer_count(&self) -> usize {
        self.history.len()
    }

    fn compute_dist(&self, map: &HashMap<u64, Point2D>) -> Option<ToroidalDist2D> {
        let mut pts = Vec::with_capacity(map.len() + 1);
        pts.push(self.self_point);
        pts.extend(map.values().copied());
        ToroidalDist2D::from_points(&pts, Some(self.self_point))
    }
}
