//! Pub/sub subscriber community (`Clique`) tracking backed by [`FracMinHashId`].
//!
//! Accumulates partial subscriber observations across multiple `Conflu` encounters via
//! unbiased FracMinHash set union and predicts subscriber presence inside candidate
//! gatherings using set containment.

use crate::wakan::modules::frac_min_hash::FracMinHashId;

/// Tracks a pub/sub topic's subscriber community (`CliqueId`) and estimated member count.
#[derive(Debug, Clone, PartialEq)]
pub struct CliqueState {
    /// Union-merged adaptive FracMinHash sketch of observed subscribers for this topic.
    pub sketch: FracMinHashId,
    /// Smoothed estimate of the total subscriber population size for this topic.
    pub est_size: f64,
}

impl CliqueState {
    /// Creates a new [`CliqueState`] from an initial subscriber observation sketch and count.
    pub fn new(initial_sketch: FracMinHashId, initial_k: usize) -> Self {
        let est = (initial_k.max(1) as f64).max(initial_sketch.estimated_cardinality());
        Self {
            sketch: initial_sketch,
            est_size: est,
        }
    }
    /// Computes the probability in `[0.0, 1.0]` that *at least one* subscriber of this clique
    /// is reached in a wire-quantized `candidate_conflu` ([`TruncatedFmhId`]) along a path
    /// with likelihood `path_likelihood`.
    pub fn prob_at_least_one_in_truncated(
        &self,
        candidate_conflu: &crate::wakan::modules::frac_min_hash::TruncatedFmhId,
        path_likelihood: f64,
    ) -> f64 {
        let clique_q = crate::wakan::modules::frac_min_hash::TruncatedFmhId::from_sketch(
            &self.sketch,
            candidate_conflu.tier,
        );
        let frac_contained = clique_q.containment(candidate_conflu);
        let p_single = (frac_contained * path_likelihood).clamp(0.0, 1.0);
        1.0 - (1.0 - p_single).powf(self.est_size.max(1.0))
    }

    /// Updates this clique model with a newly observed subscriber subset `sample` of size `k`.
    ///
    /// Merges `sample` into `self.sketch` via FracMinHash union and updates `est_size`
    /// without shrinking when `sample` is a smaller subset of an already-known community.
    pub fn observe(&mut self, sample: &FracMinHashId, k: usize) {
        if k == 0 || sample.is_empty() {
            return;
        }

        let already_known_frac = sample.containment(&self.sketch);
        let new_unique_est = (k as f64) * (1.0 - already_known_frac);

        self.sketch.merge_union(sample);
        let sketch_card = self.sketch.estimated_cardinality();

        let memory_cap = (2.0 * self.est_size).max(2.0);
        let k_f = k as f64;
        let beta = k_f / (k_f + memory_cap);

        let implied_total = (self.est_size + new_unique_est)
            .max(sketch_card)
            .max(k_f);

        self.est_size = ((1.0 - beta) * self.est_size + beta * implied_total).max(1.0);
    }

    /// Predicts how many subscribers of this clique are present inside `candidate_conflu`.
    ///
    /// Uses unbiased FracMinHash containment $\hat{C}(\text{Clique} \subseteq \text{Conflu})$
    /// scaled by `est_size`, remaining accurate even when `candidate_conflu` is a large
    /// crowd containing many non-subscriber bystanders.
    pub fn expected_members_in(&self, candidate_conflu: &FracMinHashId) -> f64 {
        let frac_contained = self.sketch.containment(candidate_conflu);
        self.est_size * frac_contained
    }

    /// Computes the probability in `[0.0, 1.0]` that *at least one* subscriber of this clique
    /// is reached in `candidate_conflu` along a path with likelihood `path_likelihood`
    /// (enough to seed gossip across the rest of the clique).
    pub fn prob_at_least_one_in(
        &self,
        candidate_conflu: &FracMinHashId,
        path_likelihood: f64,
    ) -> f64 {
        let frac_contained = self.sketch.containment(candidate_conflu);
        let p_single = (frac_contained * path_likelihood).clamp(0.0, 1.0);
        1.0 - (1.0 - p_single).powf(self.est_size.max(1.0))
    }
}
