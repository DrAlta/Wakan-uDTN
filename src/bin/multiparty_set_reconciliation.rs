use std::collections::{BTreeMap, BTreeSet};

const LEAF_THRESHOLD: usize = 4;
const MAX_KEY: u64 = u64::MAX;

/// Deterministic PRNG (XorShift64) used only to generate the test dataset.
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
    /// Content-bounded binary split over [low, mid) and [mid, high),
    /// including saturated item counts (u8) so sparser nodes defer to denser ones.
    Split {
        low: u64,
        mid: u64,
        high: u64,
        fp_left: u64,
        fp_right: u64,
        count_left: u8,
        count_right: u8,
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

    /// Simulated LoRa wire size (4-byte prefixes + 8-byte truncated hashes + 2B counts).
    fn wire_bytes(&self) -> usize {
        match self {
            // 2B header + 3*4B bounds + 2*8B fingerprints + 2*1B counts = 32 bytes
            Payload::Split { .. } => 32,
            // 2B header + 2*4B bounds + 8B per ID
            Payload::IdList { ids, .. } => 10 + (ids.len() * 8),
        }
    }
}

#[derive(Clone, Debug)]
struct Packet {
    sender: usize,
    payload: Payload,
}

struct Node {
    id: usize,
    items: BTreeSet<u64>,
    /// Maps (low, high) -> `defer_turns` (number of TDMA turns to yield to denser peers).
    pending: BTreeMap<(u64, u64), u8>,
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

    fn range_count(&self, low: u64, high: u64) -> usize {
        self.items.range(low..high).count()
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
            let count_left = self.range_count(low, mid).min(255) as u8;
            let count_right = self.range_count(mid, high).min(255) as u8;
            Payload::Split {
                low,
                mid,
                high,
                fp_left,
                fp_right,
                count_left,
                count_right,
            }
        }
    }

    /// Called when this node's TDMA slot arrives.
    /// Decrements defer counters, skips ranges yielding to denser peers, and picks the
    /// narrowest ready range (preferring non-empty ranges over empty prompt ranges).
    fn pop_next_payload(&mut self) -> Option<Payload> {
        // Find the best ready range (defer_turns == 0), prioritizing:
        // 1. Non-empty ranges over empty ranges
        // 2. Narrowest key span (high - low) first
        let ready_range = self
            .pending
            .iter()
            .filter(|(_, &defer)| defer == 0)
            .min_by_key(|&(&(low, high), _)| {
                let is_empty = self.range_count(low, high) == 0;
                (is_empty, high - low)
            })
            .map(|(&range, _)| range);

        // Decrement defer counters on all deferred ranges for the next TDMA frame.
        for defer in self.pending.values_mut() {
            if *defer > 0 {
                *defer -= 1;
            }
        }

        let range = ready_range?;

        // Optimization 1: If we hold 0 items in this range, yield 1 turn so any neighbor
        // that actually holds items in this span broadcasts them directly first.
        if self.range_count(range.0, range.1) == 0 {
            self.pending.insert(range, 1);
            // Try picking another ready non-empty range if one exists in our queue.
            let fallback = self
                .pending
                .iter()
                .filter(|&(&r, &defer)| defer == 0 && self.range_count(r.0, r.1) > 0)
                .min_by_key(|&(&(low, high), _)| high - low)
                .map(|(&r, _)| r)?;
            self.pending.remove(&fallback);
            return Some(self.build_payload(fallback.0, fallback.1));
        }

        self.pending.remove(&range);
        Some(self.build_payload(range.0, range.1))
    }

    /// Processes an overheard broadcast packet during another node's TDMA slot.
    fn on_overhear(&mut self, pkt: &Packet) {
        let (b_low, b_high) = pkt.payload.bounds();

        // Suppress any identical or wider pending ranges now superseded by this packet.
        self.pending
            .retain(|&(p_low, p_high), _| !(p_low <= b_low && p_high >= b_high));

        match &pkt.payload {
            Payload::Split {
                low,
                mid,
                high,
                fp_left,
                fp_right,
                count_left,
                count_right,
            } => {
                if self.fingerprint(*low, *mid) != *fp_left {
                    let my_count = self.range_count(*low, *mid).min(255) as u8;
                    // Optimization 2: Defer 1 turn if the sender has strictly more items
                    // in this half, letting denser peers split or send IdLists first.
                    let defer = if my_count < *count_left { 1 } else { 0 };
                    self.pending.insert((*low, *mid), defer);
                }
                if self.fingerprint(*mid, *high) != *fp_right {
                    let my_count = self.range_count(*mid, *high).min(255) as u8;
                    let defer = if my_count < *count_right { 1 } else { 0 };
                    self.pending.insert((*mid, *high), defer);
                }
            }
            Payload::IdList { low, high, ids } => {
                let sender_fp = xor_fingerprint(ids.iter().copied());
                for &id in ids {
                    self.items.insert(id);
                }
                // If our fingerprint still differs, we hold extra items in [low, high).
                if self.fingerprint(*low, *high) != sender_fp {
                    self.pending.insert((*low, *high), 0);
                }
            }
        }
    }
}

fn main() {
    let mut rng = Rng::new(42);
    let num_nodes = 6;

    // 1. Create the exact same 590-item dataset for a direct apples-to-apples benchmark.
    let mut shared_base = Vec::new();
    for _ in 0..500 {
        shared_base.push(rng.next_u64() % (MAX_KEY - 1));
    }

    let mut nodes = Vec::new();
    let mut ground_truth_union = BTreeSet::new();

    for node_id in 0..num_nodes {
        let mut set = BTreeSet::new();
        for &item in &shared_base {
            if rng.range(1, 100) <= 95 {
                set.insert(item);
            }
        }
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

    // 2. Node 0 queues the root range [0, MAX_KEY) for Slot 0.
    nodes[0].pending.insert((0, MAX_KEY), 0);

    // 3. Deterministic Round-Robin TDMA loop.
    let mut total_slots = 0usize;
    let mut active_broadcasts = 0usize;
    let mut silent_slots = 0usize;
    let mut total_bytes = 0usize;
    let mut per_node_tx = vec![0usize; num_nodes];

    loop {
        if nodes.iter().all(|n| n.pending.is_empty()) {
            break;
        }

        let tx_id = total_slots % num_nodes;
        total_slots += 1;

        if let Some(payload) = nodes[tx_id].pop_next_payload() {
            active_broadcasts += 1;
            per_node_tx[tx_id] += 1;
            total_bytes += payload.wire_bytes();

            let pkt = Packet {
                sender: tx_id,
                payload,
            };

            for rx_id in 0..num_nodes {
                if rx_id != tx_id {
                    nodes[rx_id].on_overhear(&pkt);
                }
            }
        } else {
            silent_slots += 1;
        }
    }

    // 4. Report TDMA benchmark metrics.
    let all_converged = nodes.iter().all(|n| n.items == ground_truth_union);
    let tdma_frames = (total_slots + num_nodes - 1) / num_nodes;

    println!("\nOptimized TDMA Simulation complete:");
    println!("  Converged 100% across all nodes: {}", all_converged);
    println!(
        "  Total TDMA slots elapsed:        {} ({} full round-robin frames)",
        total_slots, tdma_frames
    );
    println!(
        "  Active LoRa broadcasts:          {} ({} silent/skipped slots)",
        active_broadcasts, silent_slots
    );
    println!("  RF collisions:                   0 (guaranteed by TDMA)");
    println!(
        "  Total airtime payload:           {} bytes ({:.1} bytes/packet avg)",
        total_bytes,
        total_bytes as f64 / active_broadcasts.max(1) as f64
    );
    println!("  Broadcasts per node:             {:?}", per_node_tx);
}
