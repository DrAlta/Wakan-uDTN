#![allow(dead_code)]
/*
Here is a complete, runnable tutorial showing how to wire toroidal-dist-id into a node's lifecycle to track Conflus, Cliques (pub/sub communities), and Traveling Parties as a node moves through a network.

1. Node State Setup

Each node maintains:
• Its own deterministic coordinate on the repeating 2D plane (Point2D::from_u64(node_id)).
• A ConfluSession to track arrivals, departures, and traveling-party transitions.
• A table of known CliqueStates (one per pub/sub topic) and the subscribers seen during the current Conflu.
• A trail of finalized ConfluIds to feed into your LoRa pheromone engine.
rust
*/
use std::collections::HashMap;
use super::{
    CliqueState, ConfluSession, LeaveOutcome, Point2D, PrecisionTier, SettleOutcome,
    ToroidalDist2D, TruncatedDistId,
};

pub struct OcfNode {
    pub id: u64,
    pub point: Point2D,
    pub session: ConfluSession,
    /// Persistent pub/sub community models (`TopicId` -> `CliqueState`).
    pub cliques: HashMap<u32, CliqueState>,
    /// Subscribers observed during the *current* Conflu epoch (`TopicId` -> `PeerIds`).
    pub active_topic_peers: HashMap<u32, HashMap<u64, Point2D>>,
    /// Ordered history of finalized ConfluIds visited by this node.
    pub conflu_trail: Vec<ToroidalDist2D>,
}

impl OcfNode {
    pub fn new(id: u64) -> Self {
        let point = Point2D::from_u64(id);
        Self {
            id,
            point,
            // 3-tick sliding window for newbies to settle; 0.15 likelihood split threshold
            session: ConfluSession::new(point, 3, 0.15),
            cliques: HashMap::new(),
            active_topic_peers: HashMap::new(),
            conflu_trail: Vec::new(),
        }
    }
}

/*
2. Handling Joins, Leaves, and Ticks (Conflus & Traveling Parties)

As peers connect and disconnect, ConfluSession automatically distinguishes between entering a Conflu, splitting off as a Traveling Party, and arriving at a new Conflu. Whenever an epoch ends (EnteredNewConflu, SelfDeparted, or SessionEnded), you flush any topic subscribers seen during that epoch into CliqueState.
rust
*/
impl OcfNode {
    /// Call whenever a neighbor is discovered (e.g., via LoRa/Wi-Fi beacon).
    pub fn on_peer_joined(&mut self, now: u64, peer_id: u64, subscribed_topics: &[u32]) {
        let peer_pt = Point2D::from_u64(peer_id);
        self.session.peer_join(now, peer_id, peer_pt);

        for &topic in subscribed_topics {
            self.active_topic_peers
                .entry(topic)
                .or_default()
                .insert(peer_id, peer_pt);
        }
    }

    /// Call once per simulation tick to flush settled `newbies` and detect Traveling Party arrivals.
    pub fn on_tick(&mut self, now: u64) {
        if let SettleOutcome::EnteredNewConflu(transit_conflu_id) = self.session.tick(now) {
            // Our traveling party walked into a distinct/larger gathering:
            // record the transit ConfluId and flush topic observations from the trip.
            self.finalize_epoch(transit_conflu_id);
        }
    }

    /// Call whenever a neighbor disconnects or times out.
    pub fn on_peer_left(&mut self, peer_id: u64) {
        match self.session.peer_leave(peer_id) {
            LeaveOutcome::PeerDeparted => {
                // Single peer left our gathering; we are still in the same Conflu.
            }
            LeaveOutcome::SelfDeparted(departed_conflu_id) => {
                // We left the Conflu behind with a smaller Traveling Party!
                self.finalize_epoch(departed_conflu_id);
            }
            LeaveOutcome::SessionEnded(ended_conflu_id) => {
                // Last peer disconnected; we are now traveling solo.
                self.finalize_epoch(ended_conflu_id);
            }
        }
    }

    /// Records the finalized `ConfluId` and merges active topic observations into `CliqueState`.
    fn finalize_epoch(&mut self, finalized_conflu: ToroidalDist2D) {
        self.conflu_trail.push(finalized_conflu);

        for (topic, peers) in self.active_topic_peers.drain() {
            if peers.is_empty() {
                continue;
            }
            let k = peers.len();
            let pts: Vec<Point2D> = peers.values().copied().collect();

            if let Some(sample_dist) = ToroidalDist2D::from_points(&pts, Some(self.point)) {
                self.cliques
                    .entry(topic)
                    .and_modify(|clique| clique.observe(&sample_dist, k))
                    .or_insert_with(|| CliqueState::new(sample_dist, k));
            }
        }
    }
}
/*
3. Contact Forging: Evaluating Remote LoRa Conflu Reports

When a peer advertises a truncated ConfluId over LoRa (64, 48, 32, or 16 bits), you rehydrate it and check how many members of a target pub/sub Clique are likely to be reached there—deciding whether it's worth forging a Wi-Fi contact.
rust
*/
impl OcfNode {
    /// Decides whether a remote `Conflu` advertised over LoRa is likely to contain
    /// subscribers for `topic`, justifying forging a Wi-Fi meetup.
    pub fn should_forge_contact_for_topic(
        &self,
        topic: u32,
        wire_bytes: &[u8],
        hop_distance: usize,
        min_expected_members: f64,
    ) -> bool {
        let Some(clique) = self.cliques.get(&topic) else {
            return false;
        };

        // 1. Decode and rehydrate the distance-truncated ConfluId from LoRa bytes
        let tier = PrecisionTier::for_hop_distance(hop_distance);
        let Some(truncated) = TruncatedDistId::from_bytes(wire_bytes, tier) else {
            return false;
        };
        let remote_conflu = truncated.rehydrate();

        // 2. Estimate expected clique members present at that Conflu
        let expected = clique.expected_members_in(&remote_conflu);
        expected >= min_expected_members
    }
}
/*
4. End-to-End Walkthrough Example

Here is how a full journey plays out across four steps:
1. At Conflu A (Morning Meetup): Node 1 meets peers 10..15 (who subscribe to Topic 42). Once the 3-tick settle_timeout passes, on_tick settles oldbies into Conflu A.
2. Forming a Traveling Party: Peers 12..15 disconnect (LeaveOutcome::PeerDeparted), then 10 and 11 stay with Node 1 while the remaining anchors disconnect—triggering LeaveOutcome::SelfDeparted(conflu_a). Node 1 pushes conflu_a to conflu_trail and updates CliqueState for Topic 42.
3. Arriving at Conflu B (Afternoon Gathering): Traveling party {1, 10, 11} walks into a new group 20..28. After settle_timeout, on_tick sees the incoming group exceeds/diverges from the 3-node party and returns SettleOutcome::EnteredNewConflu(transit_id)—recording the transit hop and transitioning cleanly into Conflu B.
4. LoRa Contact Forging: Later, Node 1 hears a 32-bit TruncatedDistId beacon from 6 hops away, rehydrates it, and calls should_forge_contact_for_topic(42, ...) to decide whether to wake up Wi-Fi and forward Topic 42 bundles toward that path.
Would you like to add backward-chained pheromone trail matching and ticket-lottery meeting_counts decay to toroidal-dist-id next so conflu_trail automatically builds the multi-hop routing graph?
*/