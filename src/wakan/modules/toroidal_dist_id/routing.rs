use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use super::{CliqueState, ConfluGraph, ConfluKey, MeetingCounts, Point2D, ToroidalDist2D};

/// Routing destination: either a specific `NodeId` or a pub/sub `CliqueState`.
#[derive(Debug, Clone)]
pub enum RoutingTarget<'a> {
    Node(u64),
    Clique(&'a CliqueState),
}

/// Configuration for Shortest-Path Tree + Belief Propagation routing.
#[derive(Debug, Clone, Copy)]
pub struct RoutingConfig {
    /// Minimum destination-meeting likelihood to keep a candidate target `Conflu`.
    pub min_target_likelihood: f64,
    /// Penalty factor applied to secondary (non-SPT) belief propagation paths in `(0.0, 1.0)`.
    pub non_spt_penalty: f64,
    /// Number of belief propagation sweeps across non-tree edges.
    pub bp_iterations: usize,
    /// Minimum score advantage required to hand off a bundle to another peer in the `Conflu`.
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

/// A peer's cooperative bid announced inside an active Wi-Fi `Conflu`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarrierBid {
    pub peer_id: u64,
    /// Combined likelihood of this peer delivering the bundle to the target via `best_conflu`.
    pub score: f64,
    pub best_conflu: Option<ConfluKey>,
}

/// Wrapper for max-heap Dijkstra over log-probabilities / product likelihoods.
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

impl ConfluGraph {
    /// Returns all unique `ConfluKey` vertices present in the graph.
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
            let dist = key.rehydrate();
            let likelihood = match target {
                RoutingTarget::Node(dst_id) => {
                    // Combine normalized Gaussian curve height at dst_id with empirical meeting history
                    let height = dist.point_height(Point2D::from_u64(*dst_id));
                    let empirical = meetings.meeting_likelihood(*dst_id, &dist);
                    height.max(empirical)
                }
                RoutingTarget::Clique(clique) => {
                    // Likelihood that a member of `clique` appears in this `Conflu`
                    let sim = clique.dist.sample_likelihood(&dist);
                    let cover = clique.dist.member_capture_probability(&dist);
                    (sim * cover).sqrt()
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
    /// 2. Damped Belief Propagation across non-SPT edges using
    ///    `(visited_val - init_val) * edge_likelihood * penalty`, skipping the SPT parent.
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
        let mut current_val = init_val.clone();
        let penalty = cfg.non_spt_penalty.clamp(0.0, 1.0);

        // Process nodes in descending order of initial SPT reachability
        let mut order: Vec<(ConfluKey, f64)> = init_val.iter().map(|(&k, &v)| (k, v)).collect();
        order.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal));

        for iter in 0..cfg.bp_iterations {
            let mut next_val = current_val.clone();

            for &(u, u_init) in &order {
                let u_cur = current_val.get(&u).copied().unwrap_or(0.0);
                // On the first pass, propagate full SPT value; on subsequent passes,
                // propagate only the newly gained surplus `(u_cur - u_init)` to prevent feedback loops.
                let delta = if iter == 0 {
                    u_cur
                } else {
                    (u_cur - u_init).max(0.0)
                };

                if delta <= 0.0 {
                    continue;
                }

                let parent_of_u = spt_parent.get(&u).copied();

                for (v, edge_w) in self.outgoing_neighbors(u) {
                    // Never propagate back to u's own SPT parent or along the tree edge already counted in iter 0
                    if Some(v) == parent_of_u {
                        continue;
                    }
                    if iter == 0 && spt_parent.get(&v) == Some(&u) {
                        continue;
                    }

                    let v_cur = next_val.get(&v).copied().unwrap_or(0.0);
                    let contribution = delta * edge_w * penalty;
                    // Noisy-OR combination keeps combined probability strictly bounded in [0.0, 1.0]
                    let updated = 1.0 - (1.0 - v_cur) * (1.0 - contribution).clamp(0.0, 1.0);
                    next_val.insert(v, updated);
                }
            }

            current_val = next_val;
        }

        current_val
    }

    /// Step 3: Evaluates a single node's cooperative bid for carrying a bundle toward `target`.
    ///
    /// Combines the node's likelihood of reaching each candidate `Conflu` (either currently
    /// active or via its known `MeetingCounts` entry points) with `target_scores`.
    pub fn evaluate_node_bid(
        &mut self,
        node_id: u64,
        active_conflu: Option<&ToroidalDist2D>,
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

        // Gather entry Conflus this node can reach directly (active Conflu + personal meeting history)
        let mut entry_conflus: Vec<(ConfluKey, f64)> = Vec::new();
        if let Some(curr) = active_conflu {
            let k = self.resolve_or_insert_key(curr);
            entry_conflus.push((k, 1.0));
        }
        for (hist_dist, weight) in meetings.candidate_conflus_for_peer(node_id) {
            let k = self.resolve_or_insert_key(&hist_dist);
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

    /// Step 4: Given bids announced by all peers inside the current Wi-Fi `Conflu`, selects the
    /// single best carrier to hand off the bundle to (or returns `None` if `holder_id` should keep it).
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
