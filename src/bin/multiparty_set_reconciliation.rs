use std::collections::{BTreeMap, BTreeSet};

const LEAF_THRESHOLD: usize = 4;
const MAX_KEY: u64 = u64::MAX;

/// Deterministic PRNG (XorShift64) so the simulation runs with zero external crates.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, min: u64, max_inclusive: u64) -> u64 {
        min + (self.next_u64() % (max_inclusive - min + 1))
    }
}

/// Mixes a 64-bit ID before XORing so weak bit patterns don't cancel out.
fn mix64(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn xor_fingerprint<I: IntoIterator<Item = u64>>(iter: I) -> u64 {
    iter.into_iter().fold(0u64, |acc, id| acc ^ mix64(id))
}

#[derive(Clone, Debug)]
enum Payload {
    /// Content-bounded binary split over [low, mid) and [mid, high).
    Split {
        low: u64,
        mid: u64,
        high: u64,
        fp_left: u64,
        fp_right: u64,
    },
    /// Base-case raw ID list for small mismatched spans.
    IdList {
        low: u64,
        high: u64,
        ids: Vec<u64>,
    },
}

impl Payload {
    fn bounds(&self) -> (u64, u64) {
        match self {
            Payload::Split { low, high, .. } => (*low, *high),
            Payload::IdList { low, high, .. } => (*low, *high),
        }
    }

    /// Simulated LoRa wire size (using 4-byte prefixes + 8-byte truncated hashes).
    fn wire_bytes(&self) -> usize {
        match self {
            // 2B header + 3*4B bounds (low, mid, high) + 2*8B fingerprints = 30 bytes
            Payload::Split { .. } => 30,
            // 2B header + 2*4B bounds (low, high) + 8B per ID
            Payload::IdList { ids, .. } => 10 + (ids.len() * 8),
        }
    }
}

#[derive(Clone, Debug)]
struct Packet {
    sender: usize,
    payload: Payload,
}

#[derive(Clone, Debug)]
struct PendingTx {
    fire_tick: u64,
    payload: Payload,
}

struct Node {
    id: usize,
    items: BTreeSet<u64>,
    /// Keyed by (low, high) range so duplicate tasks for the same span merge cleanly.
    pending: BTreeMap<(u64, u64), PendingTx>,
}

impl Node {
    fn new(id: usize, items: BTreeSet<u64>) -> Self {
        Self {
            id,
            items,
            pending: BTreeMap::new(),
        }
    }

    fn range_items(&self, low: u64, high: u64) -> Vec<u64> {
        self.items.range(low..high).copied().collect()
    }

    fn fingerprint(&self, low: u64, high: u64) -> u64 {
        xor_fingerprint(self.items.range(low..high).copied())
    }

    /// Builds either an IdList (if <= LEAF_THRESHOLD) or a median Split for [low, high).
    fn build_payload(&self, low: u64, high: u64) -> Payload {
        let items = self.range_items(low, high);
        if items.len() <= LEAF_THRESHOLD {
            Payload::IdList {
                low,
                high,
                ids: items,
            }
        } else {
            let mid = items[items.len() / 2];
            let fp_left = self.fingerprint(low, mid);
            let fp_right = self.fingerprint(mid, high);
            Payload::Split {
                low,
                mid,
                high,
                fp_left,
                fp_right,
            }
        }
    }
    /// 1. Widen jitter so 5+ disagreeing nodes don't pick the same slot.
    fn schedule_range(&mut self, low: u64, high: u64, now: u64, rng: &mut Rng) {
        let local_count = self.items.range(low..high).count() as u64;
        let density_delay = if local_count == 0 {
            40 // Wait for nodes that actually hold items in this span to speak first
        } else {
            (32 / local_count).max(1)
        };
        let jitter = rng.range(1, 24); // Wider contention window for 6+ nodes
        let fire_tick = now + density_delay + jitter;

        let payload = self.build_payload(low, high);
        self.pending
            .entry((low, high))
            .and_modify(|existing| {
                if fire_tick < existing.fire_tick {
                    existing.fire_tick = fire_tick;
                    existing.payload = payload.clone();
                }
            })
            .or_insert(PendingTx { fire_tick, payload });
    }

    /// Processes an overheard broadcast packet from a peer.
    fn on_overhear(&mut self, pkt: &Packet, now: u64, rng: &mut Rng) {
        let (b_low, b_high) = pkt.payload.bounds();

        // 1. Only suppress pending ranges that are IDENTICAL to or WIDER than the overheard range.
        // Never cancel a narrower, already-refined child sub-range!
        self.pending
            .retain(|&(p_low, p_high), _| !(p_low <= b_low && p_high >= b_high));

        // 2. Carrier-sense defer: if our earliest timer is about to fire right now,
        // add a small random defer so everyone doesn't jump onto the channel the instant it clears.
        if let Some((_, tx)) = self.pending.iter_mut().min_by_key(|(_, tx)| tx.fire_tick) {
            if tx.fire_tick <= now + 1 {
                tx.fire_tick = now + rng.range(2, 18);
            }
        }

        match &pkt.payload {
            Payload::Split {
                low,
                mid,
                high,
                fp_left,
                fp_right,
            } => {
                if self.fingerprint(*low, *mid) != *fp_left {
                    self.schedule_range(*low, *mid, now, rng);
                }
                if self.fingerprint(*mid, *high) != *fp_right {
                    self.schedule_range(*mid, *high, now, rng);
                }
            }
            Payload::IdList { low, high, ids } => {
                let sender_fp = xor_fingerprint(ids.iter().copied());
                for &id in ids {
                    self.items.insert(id);
                }
                if self.fingerprint(*low, *high) != sender_fp {
                    self.schedule_range(*low, *high, now, rng);
                }
            }
        }
    }
}

fn main() {
    let mut rng = Rng::new(42);
    let num_nodes = 6;

    // 1. Create a shared base log of 500 items, plus divergent/missing items per node.
    let mut shared_base = Vec::new();
    for _ in 0..500 {
        shared_base.push(rng.next_u64() % (MAX_KEY - 1));
    }

    let mut nodes = Vec::new();
    let mut ground_truth_union = BTreeSet::new();

    for node_id in 0..num_nodes {
        let mut set = BTreeSet::new();
        // Each node has ~95% of the shared base log
        for &item in &shared_base {
            if rng.range(1, 100) <= 95 {
                set.insert(item);
            }
        }
        // Each node also appends 15 unique local items
        for _ in 0..15 {
            set.insert(rng.next_u64() % (MAX_KEY - 1));
        }
        ground_truth_union.extend(set.iter().copied());
        nodes.push(Node::new(node_id, set));
    }

    println!(
        "Initial state: {} nodes, target union = {} unique items",
        num_nodes,
        ground_truth_union.len()
    );
    for n in &nodes {
        println!(
            "  Node {}: {} items (missing {} items)",
            n.id,
            n.items.len(),
            ground_truth_union.len() - n.items.len()
        );
    }

    // 2. Node 0 initiates by scheduling the root range [0, MAX_KEY) at tick 0.
    let init_payload = nodes[0].build_payload(0, MAX_KEY);
    nodes[0].pending.insert(
        (0, MAX_KEY),
        PendingTx {
            fire_tick: 0,
            payload: init_payload,
        },
    );

    // 3. Discrete-slot LoRa broadcast simulation loop.
    let mut tick = 0u64;
    let mut packets_sent = 0usize;
    let mut total_bytes = 0usize;
    let mut collisions = 0usize;

    while tick < 100_000 {
        // Find all nodes whose earliest timer is due on this slot.
        let mut ready_nodes = Vec::new();
        for node in &nodes {
            if let Some((_, tx)) = node.pending.iter().min_by_key(|(_, tx)| tx.fire_tick) {
                if tx.fire_tick <= tick {
                    ready_nodes.push(node.id);
                }
            }
        }

        // 2. Each node only contends with its SINGLE earliest pending range.
        let mut ready_nodes = Vec::new();
        for node in &nodes {
            if let Some((_, tx)) = node.pending.iter().min_by_key(|(_, tx)| tx.fire_tick) {
                if tx.fire_tick <= tick {
                    ready_nodes.push(node.id);
                }
            }
        }

        if ready_nodes.len() > 1 {
            collisions += 1;
            for node_id in ready_nodes {
                if let Some((&range_key, _)) = nodes[node_id]
                    .pending
                    .iter()
                    .min_by_key(|(_, tx)| tx.fire_tick)
                {
                    if let Some(tx) = nodes[node_id].pending.get_mut(&range_key) {
                        // 3. Wider randomized backoff on collision
                        tx.fire_tick = tick + rng.range(2, 100);
                    }
                }
            }
        } else {
                    if ready_nodes.is_empty() {
            // Advance clock directly to the next scheduled timer if any remain.
            let next_tick = nodes
                .iter()
                .filter_map(|n| n.pending.values().map(|tx| tx.fire_tick).min())
                .min();
            match next_tick {
                Some(t) => {
                    tick = t;
                    continue;
                }
                None => break, // All queues empty -> protocol converged!
            }
        }
            // Clean single broadcast heard by all other nodes.
            let tx_id = ready_nodes[0];
            let (&range_key, _) = nodes[tx_id]
                .pending
                .iter()
                .min_by_key(|(_, tx)| tx.fire_tick)
                .unwrap();
            let tx = nodes[tx_id].pending.remove(&range_key).unwrap();

            let pkt = Packet {
                sender: tx_id,
                payload: tx.payload,
            };
            packets_sent += 1;
            total_bytes += pkt.payload.wire_bytes();

            for rx_id in 0..num_nodes {
                if rx_id != tx_id {
                    nodes[rx_id].on_overhear(&pkt, tick, &mut rng);
                }
            }
        }

        tick += 1;
    }

    // 4. Verify 100% convergence across all nodes.
    let mut iter = nodes.iter();
    let Some(x) = iter.next() else {panic!()};
    let y = &x.items;
    let all_converged = iter.all(|n| &n.items == y);
    println!("\nSimulation complete:");
    println!("  Converged 100% across all nodes: {}", all_converged);
    println!("  Total LoRa broadcasts:           {}", packets_sent);
    println!("  Total RF collisions:             {}", collisions);
    println!(
        "  Total airtime payload:           {} bytes ({:.1} bytes/packet avg)",
        total_bytes,
        total_bytes as f64 / packets_sent.max(1) as f64
    );
    println!("  Simulated time slots elapsed:    {}", tick);
}
*/