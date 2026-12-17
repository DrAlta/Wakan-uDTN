use std::collections::HashMap;

use super::dist::{Point2D, ToroidalDist2D};

/// Outcome of flushing settled `newbies` after the arrival sliding window expires.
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

/// Tracks active and historical peers with a sliding-window `newbies` debounce buffer
/// and a capture-recapture `est_size` estimate of the current `Conflu` / travel party.
#[derive(Debug, Clone)]
pub struct ConfluSession {
    self_point: Point2D,
    /// Established members currently present in the Conflu / travel party.
    oldbies: HashMap<u64, Point2D>,
    /// All unique members seen during the current Conflu epoch (for leave detection).
    history: HashMap<u64, Point2D>,
    /// Newly arrived peers waiting for the sliding-window timeout to settle.
    newbies: HashMap<u64, Point2D>,
    /// Estimated total size of the current Conflu / travel party.
    est_size: f64,
    /// Timestamp of the most recent join event.
    last_join_time: Option<u64>,
    /// Sliding-window debounce duration before evaluating `newbies` against `oldbies`.
    settle_timeout: u64,
    /// Likelihood threshold for departure and new-Conflu detection.
    departure_threshold: f64,
}

impl ConfluSession {
    pub fn new(self_point: Point2D, settle_timeout: u64, departure_threshold: f64) -> Self {
        Self {
            self_point,
            oldbies: HashMap::new(),
            history: HashMap::new(),
            newbies: HashMap::new(),
            est_size: 1.0,
            last_join_time: None,
            settle_timeout,
            departure_threshold: departure_threshold.clamp(1e-4, 0.99),
        }
    }

    /// Records a peer joining at `now` and resets the `newbies` sliding-window timeout.
    pub fn peer_join(&mut self, now: u64, peer_id: u64, peer_point: Point2D) {
        if self.oldbies.contains_key(&peer_id) {
            return;
        }
        self.newbies.insert(peer_id, peer_point);
        self.last_join_time = Some(now);
    }

    /// Evaluates settled `newbies` once `now - last_join_time >= settle_timeout`.
    /// Call this once per simulation tick before handling departures or routing.
    pub fn tick(&mut self, now: u64) -> SettleOutcome {
        let last_join = match self.last_join_time {
            Some(t) if now.saturating_sub(t) >= self.settle_timeout => t,
            _ => return SettleOutcome::NoChange,
        };
        let _ = last_join;
        self.last_join_time = None;

        if self.newbies.is_empty() {
            return SettleOutcome::NoChange;
        }

        // Case 1: Solo node arriving at its first Conflu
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
                // Compare newbie group size against our travel party's estimated size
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

            // Absorb newbies into the new Conflu's active set and reset history & est_size
            for (id, pt) in self.newbies.drain() {
                self.oldbies.insert(id, pt);
            }
            self.history = self.oldbies.clone();
            self.est_size = (self.oldbies.len() + 1) as f64;

            SettleOutcome::EnteredNewConflu(finalized_transit)
        } else {
            // Lagging members or minor additions to the same party/Conflu
            if let (Some(old_d), Some(new_d)) = (old_dist, new_dist) {
                let p_cover = old_d.member_capture_probability(&new_d);
                let implied = (newbie_count as f64 / p_cover).max(newbie_count as f64);
                self.est_size = (0.7 * self.est_size + 0.3 * implied).max((self.oldbies.len() + newbie_count + 1) as f64);
            }

            for (id, pt) in self.newbies.drain() {
                self.oldbies.insert(id, pt);
                self.history.insert(id, pt);
            }
            SettleOutcome::MergedIntoCurrent
        }
    }

    /// Handles a peer disconnecting and checks whether the local node left the `Conflu`.
    pub fn peer_leave(&mut self, peer_id: u64) -> super::LeaveOutcome {
        // If they left before the newbies window even settled, just drop them silently
        if self.newbies.remove(&peer_id).is_some() {
            if self.newbies.is_empty() {
                self.last_join_time = None;
            }
            return super::LeaveOutcome::PeerDeparted;
        }

        self.oldbies.remove(&peer_id);

        if self.history.is_empty() {
            return super::LeaveOutcome::PeerDeparted;
        }

        let hist_dist = self.compute_dist(&self.history, true);

        if self.oldbies.is_empty() {
            self.history.clear();
            self.est_size = 1.0;
            return match hist_dist {
                Some(id) => super::LeaveOutcome::SessionEnded(id),
                None => super::LeaveOutcome::PeerDeparted,
            };
        }

        let curr_dist = self.compute_dist(&self.oldbies, true);

        if let (Some(hist), Some(curr)) = (hist_dist, curr_dist) {
            if hist.sample_likelihood(&curr) < self.departure_threshold {
                // We left the Conflu with a smaller travel party: update est_size to the party size
                self.history = self.oldbies.clone();
                self.est_size = (self.oldbies.len() + 1) as f64;
                return super::LeaveOutcome::SelfDeparted(hist);
            }
        }

        super::LeaveOutcome::PeerDeparted
    }

    fn compute_dist(&self, map: &HashMap<u64, Point2D>, include_self: bool) -> Option<ToroidalDist2D> {
        let mut pts = Vec::with_capacity(map.len() + usize::from(include_self));
        if include_self {
            pts.push(self.self_point);
        }
        pts.extend(map.values().copied());
        let anchor = if include_self { Some(self.self_point) } else { None };
        ToroidalDist2D::from_points(&pts, anchor)
    }
}
