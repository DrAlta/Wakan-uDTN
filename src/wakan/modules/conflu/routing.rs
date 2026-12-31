//! Cooperative carrier routing types and configuration for Shortest-Path Tree (SPT)
//! and damped Belief Propagation over [`super::ConfluGraph`].

use std::cmp::Ordering;

use crate::wakan::modules::conflu::{CliqueState, ConfluKey, ConfluSketch};

/// Routing destination: either a specific target node (`u64`) or a pub/sub [`CliqueState`].
#[derive(Debug, Clone)]
pub enum RoutingTarget<'a, S: ConfluSketch> {
    /// Unicast destination identified by its 64-bit node ID.
    Node(u64),
    /// Multicast / pub-sub community modeled by its accumulated [`CliqueState`].
    Clique(&'a CliqueState<S>),
}

/// Configuration parameters for Shortest-Path Tree + Belief Propagation routing.
#[derive(Debug, Clone, Copy)]
pub struct RoutingConfig {
    /// Minimum destination-meeting likelihood required to retain a candidate target `Conflu`.
    pub min_target_likelihood: f64,
    /// Damping penalty in `(0.0, 1.0)` applied to secondary (non-SPT) belief propagation paths.
    pub non_spt_penalty: f64,
    /// Number of belief propagation sweeps across non-tree edges.
    pub bp_iterations: usize,
    /// Minimum delivery-score advantage required to hand off a bundle to another peer.
    pub handoff_margin: f64,
}

impl Default for RoutingConfig {
    fn default() -> Self {
        Self {
            min_target_likelihood: 0.05,
            non_spt_penalty: 0.5,
            bp_iterations: 2,
            handoff_margin: 1e-4,
        }
    }
}

/// A peer's cooperative delivery bid announced over the LoRa control plane.
#[derive(Debug, PartialEq)]
pub struct CarrierBid<S: ConfluSketch> {
    /// 64-bit identifier of the bidding peer.
    pub peer_id: u64,
    /// Estimated end-to-end probability of delivering the bundle via `best_conflu`.
    pub score: f64,
    /// Canonical `Conflu` key through which the peer expects to reach the target.
    pub best_conflu: Option<ConfluKey<S>>,
}

impl<S: ConfluSketch> Clone for CarrierBid<S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S: ConfluSketch> Copy for CarrierBid<S> {}

/// Max-heap entry used by Dijkstra's Shortest-Path Tree initialization over product likelihoods.
#[derive(Debug, PartialEq)]
pub struct HeapEntry<S: ConfluSketch> {
    /// Cumulative path probability in `[0.0, 1.0]`.
    pub prob: f64,
    /// Candidate `Conflu` vertex key.
    pub node: ConfluKey<S>,
}

impl<S: ConfluSketch> Clone for HeapEntry<S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S: ConfluSketch> Copy for HeapEntry<S> {}

impl<S: ConfluSketch> Eq for HeapEntry<S> {}

impl<S: ConfluSketch> Ord for HeapEntry<S> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.prob
            .partial_cmp(&other.prob)
            .unwrap_or(Ordering::Equal)
    }
}

impl<S: ConfluSketch> PartialOrd for HeapEntry<S> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
