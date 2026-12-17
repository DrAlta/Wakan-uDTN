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

struct Node {
    id: usize,
    items: BTreeSet<u64>,
    /// Set of mismatched ranges (low, high) awaiting transmission in our TDMA slot.
    pending: BTreeSet<(u64, u64)>,
}

impl Node {
    fn new(id: usize, items: BTreeSet<u64>) -> Self {
        Self {
            id,
            items,
            pending: BTreeSet::new(),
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

    /// Picks the narrowest pending range first so leaf IdLists heal neighbors early.
    fn pop_next_payload(&mut self) -> Option<Payload> {
        let best_range = self
            .pending
            .iter()
            .min_by_key(|&&(low, high)| high - low)
            .copied()?;
        self.pending.remove(&best_range);
        Some(self.build_payload(best_range.0, best_range.1))
    }

    /// Processes an overheard broadcast packet during another node's TDMA slot.
    fn on_overhear(&mut self, pkt: &Packet) {
        let (b_low, b_high) = pkt.payload.bounds();

        // Suppress any identical or wider pending ranges now superseded by this packet.
        self.pending
            .retain(|&(p_low, p_high)| !(p_low <= b_low && p_high >= b_high));

        match &pkt.payload {
            Payload::Split {
                low,
                mid,
                high,
                fp_left,
                fp_right,
            } => {
                if self.fingerprint(*low, *mid) != *fp_left {
                    self.pending.insert((*low, *mid));
                }
                if self.fingerprint(*mid, *high) != *fp_right {
                    self.pending.insert((*mid, *high));
                }
            }
            Payload::IdList { low, high, ids } => {
                let sender_fp = xor_fingerprint(ids.iter().copied());
                for &id in ids {
                    self.items.insert(id);
                }
                // If our fingerprint still differs, we hold extra items in [low, high).
                if self.fingerprint(*low, *high) != sender_fp {
                    self.pending.insert((*low, *high));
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
    nodes[0].pending.insert((0, MAX_KEY));

    // 3. Deterministic Round-Robin TDMA loop.
    let mut total_slots = 0usize;
    let mut active_broadcasts = 0usize;
    let mut silent_slots = 0usize;
    let mut total_bytes = 0usize;
    let mut per_node_tx = vec![0usize; num_nodes];

    loop {
        // Stop once every node's pending queue is empty.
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
            // Node has no mismatched ranges to report -> stays silent to save airtime.
            silent_slots += 1;
        }
    }

    // 4. Report TDMA benchmark metrics.
    let all_converged = nodes.iter().all(|n| n.items == ground_truth_union);
    let tdma_frames = (total_slots + num_nodes - 1) / num_nodes;

    println!("\nTDMA Simulation complete:");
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
