//! Adaptive session tracking for `Conflu` gatherings and traveling-party transitions.
//!
//! Uses a zero-config Welford online inter-arrival window to group simultaneous beacon
//! arrivals into waves and [`FracMinHashId`] set containment to detect departures and
//! arrivals into new gatherings.

use std::collections::HashSet;

use crate::wakan::modules::frac_min_hash::FracMinHashId;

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
    /// Identifier of the local node owning this session.
    self_id: u64,
    /// Established peer IDs currently present in the active `Conflu` or traveling party.
    oldbies: HashSet<u64>,
    /// All unique peer IDs observed during the current `Conflu` epoch (used for leave detection).
    history: HashSet<u64>,
    /// Newly discovered peer IDs accumulating in the current arrival wave.
    newbies: HashSet<u64>,
    /// Estimated total member count of the current `Conflu` or traveling party (including self).
    est_size: f64,

    // --- Welford online inter-arrival statistics (seeded so mean + 1 SD == beacon_interval) ---
    heartbeat_interval: f64,
    last_join_time: Option<u64>,
    delta_count: u64,
    delta_mean: f64,
    delta_m2: f64,

    /// Outcome buffered when a late `peer_join` flushes an expired wave prior to `tick()`.
    deferred_outcome: Option<SettleOutcome>,

    /// Containment cutoff in `(0.0, 1.0)` for `Conflu` departure and arrival splits.
    departure_threshold: f64,
}

impl ConfluSession {
    /// Creates a new [`ConfluSession`] where Welford's inter-arrival state is seeded with
    /// `count = 1` such that `mean + 1 SD == beacon_interval`.
    ///
    /// # Arguments
    /// * `self_id` - The 64-bit node identifier of the local router.
    /// * `beacon_interval` - Expected control-plane beacon period used to seed wave timing.
    /// * `departure_threshold` - Minimum containment fraction required to remain in the same `Conflu`.
    pub fn new(self_id: u64, beacon_interval: u64, departure_threshold: f64) -> Self {
        let hb = (beacon_interval.max(1)) as f64;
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

    /// Returns `(mean, sd)` of inter-arrival intervals directly from Welford's online state.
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

    /// Returns `true` if `dt` falls within one standard deviation above the running mean.
    #[inline]
    fn within_one_sd(dt: f64, mean: f64, sd: f64) -> bool {
        dt <= mean + sd
    }

    /// Records a newly discovered neighbor at timestamp `now`.
    ///
    /// If the gap since the previous arrival exceeds `mean + 1 SD`, any settled `newbies`
    /// wave is flushed first before opening a new arrival wave.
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

    /// Resets Welford wave timing back to the initial `beacon_interval` prior.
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
    ///
    /// * If the departing peer was still an unsettled newbie, removes it from `newbies`
    ///   (resetting wave timing if `newbies` becomes empty) and returns [`LeaveOutcome::PeerDeparted`].
    /// * If no established peers remain in `oldbies`, either promotes pending `newbies` into a
    ///   new session ([`LeaveOutcome::SelfDeparted`]) or ends the session cleanly
    ///   ([`LeaveOutcome::SessionEnded`]) and resets wave timing.
    /// * Otherwise, compares the current `oldbies` sketch against the full-epoch `history`
    ///   sketch via FracMinHash containment; if containment drops below `departure_threshold`,
    ///   emits [`LeaveOutcome::SelfDeparted`] and starts a fresh epoch with the remaining party.
    pub fn peer_leave(&mut self, peer_id: u64) -> LeaveOutcome {
        if self.newbies.remove(&peer_id) {
            if self.newbies.is_empty() {
                self.reset_wave_stats();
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

        // Because `oldbies ⊆ history`, `hist.containment(&curr)` estimates `|curr| / |history|`,
        // i.e., the fraction of the original gathering still co-located with us.
        if let (Some(hist), Some(curr)) = (hist_sketch, curr_sketch) {
            if hist.containment(&curr) < self.departure_threshold {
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

    /// Total unique peers seen during the current `Conflu` epoch (excluding self).
    pub fn historical_peer_count(&self) -> usize {
        self.history.len()
    }

    /// Evaluates a settled `newbies` wave to decide whether it merges into the current
    /// `Conflu` or represents entering a distinct gathering.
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
                // If the arriving wave has low overlap with existing members AND constitutes
                // a substantial influx relative to our current party size, treat it as a new Conflu.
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

    /// Builds a [`FracMinHashId`] from a peer set, optionally including `self.self_id`.
    fn compute_sketch(&self, set: &HashSet<u64>, include_self: bool) -> Option<FracMinHashId> {
        let iter = set
            .iter()
            .copied()
            .chain(include_self.then_some(self.self_id));
        FracMinHashId::from_nodes(iter)
    }
}
