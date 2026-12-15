#![allow(dead_code)]
use std::collections::{BTreeMap, HashSet, VecDeque};

/// Scaled 64-address stress-test space: P = 6 bits (0..64), M = 3 layers (L = 0..=2).
pub const P_BITS: u8 = 6;
pub const NUM_LAYERS: usize = (P_BITS / 2) as usize; // 3 layers: 0, 1, 2
pub const L_MAX: usize = NUM_LAYERS - 1; // 2
pub const MAX_GURU_NEIGHBORS: usize = 4;
pub const MAX_ADDR: u16 = (1 << P_BITS) - 2; // 62 -> 63 total nodes (0, 62..=1)

pub type Address = u16;
pub type BundlphinId = u64;

/// Base-4 digit (0..4) of `addr` at `layer` (0 = root/MSB, L_MAX = leaf/LSB).
pub fn layer_digit(addr: Address, layer: usize) -> usize {
    debug_assert!(layer < NUM_LAYERS);
    let shift = (P_BITS as usize) - 2 * (layer + 1);
    ((addr >> shift) & 0b11) as usize
}

/// Bucket prefix at `layer` (top `2 * layer` bits).
pub fn bucket_prefix(addr: Address, layer: usize) -> u16 {
    debug_assert!(layer < NUM_LAYERS);
    if layer == 0 {
        0
    } else {
        let shift = (P_BITS as usize) - 2 * layer;
        addr >> shift
    }
}

/// Deepest layer (0..=L_MAX) whose bucket contains both `a` and `b`.
pub fn deepest_shared_layer(a: Address, b: Address) -> usize {
    for layer in (0..NUM_LAYERS).rev() {
        if bucket_prefix(a, layer) == bucket_prefix(b, layer) {
            return layer;
        }
    }
    0
}

#[derive(Debug, Clone)]
pub struct ShortCutSidecar {
    pub sidecar_id: BundlphinId,
    pub parent_bundlphin: BundlphinId,
    /// Spliced shorter Undernet path from the branching relay to the destination/merge point.
    pub route: Vec<Address>,
}

#[derive(Debug, Clone)]
pub struct FyiSidecar {
    pub sidecar_id: BundlphinId,
    pub parent_bundlphin: BundlphinId,
    /// Closer overlay peer discovered by an intermediate relay.
    pub query_address: Address,
    /// Estimated hop distance from `query_address` to the target representative.
    pub distance_to_target: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rep {
    /// No known representative or forwarder for this bucket slot.
    Unanchored,
    /// Direct representative within local Guru Knowledge.
    Rep(Address),
    /// Stepping-stone peer within local Guru Knowledge leading toward `rep`.
    Forwarder {
        rep: Address,
        forwarder: Address,
        hops: u8,
    },
}

impl Rep {
    pub fn representative(&self) -> Option<Address> {
        match *self {
            Rep::Unanchored => None,
            Rep::Rep(addr) => Some(addr),
            Rep::Forwarder { rep, .. } => Some(rep),
        }
    }

    pub fn next_hop(&self) -> Option<Address> {
        match *self {
            Rep::Unanchored => None,
            Rep::Rep(addr) => Some(addr),
            Rep::Forwarder { forwarder, .. } => Some(forwarder),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SourceRouteSidecar {
    pub sidecar_id: BundlphinId,
    pub parent_bundlphin: BundlphinId,
    pub route: Vec<Address>,
}

#[derive(Debug, Clone, Default)]
pub struct RouteTakenSidecar {
    pub sidecar_id: BundlphinId,
    pub parent_bundlphin: BundlphinId,
    pub route_taken: Vec<Address>,
}

#[derive(Debug, Clone)]
pub enum SidecarPayload {
    RouteTaken(RouteTakenSidecar),
    SourceRoute(SourceRouteSidecar),
    Fyi(FyiSidecar),
    ShortCut(ShortCutSidecar),
}

#[derive(Debug, Clone)]
pub struct SidecarPacket {
    pub sidecar_id: BundlphinId,
    pub parent_bundlphin: BundlphinId,
    pub payload: SidecarPayload,
}

#[derive(Debug, Clone)]
pub enum Payload {
    /// 1-hop physical discovery beacon (no mandatory sidecars).
    Beacon,
    /// CircuitRequest (CREQ): `RouteTaken` sidecar mandatory.
    Creq {
        origin: Address,
        target: Address,
        max_hops: usize,
    },
    /// Grafting Info: `RouteTaken` + `SourceRoute` sidecars mandatory.
    GraftingInfo {
        sender: Address,
        entries: Vec<(usize, usize, Address, u8)>, // (layer, slot, rep, hops)
    },
    /// Bucket-targeted RREQ: `RouteTaken` sidecar mandatory.
    BucketRreq {
        origin: Address,
        target_layer: usize,
        target_prefix: u16,
        target_slot: usize,
    },
    /// BucketRrep: `RouteTaken` + `SourceRoute` sidecars mandatory.
    BucketRrep {
        rep: Address,
        target_layer: usize,
        target_prefix: u16,
        target_slot: usize,
    },
    /// Upward Node Join: `RouteTaken` + `SourceRoute` sidecars mandatory.
    Join {
        joining_node: Address,
        target_layer: usize,
        target_slot: usize,
    },
    /// Terminal Bucket Overlay flood: `RouteTaken` sidecar mandatory.
    OverlayFlood {
        joining_node: Address,
        layer: usize,
        bucket_prefix: u16,
    },
    /// Application Data Bundlphin: `RouteTaken` + `SourceRoute` sidecars mandatory.
    Data { text: String },
    /// GuruRouteRequest (GRREQ): sent by destination back down the taken route
    /// asking `pupil_address` to adopt a shorter path via `query_address`.
    Grreq {
        pupil_address: Address,
        query_address: Address,
        target_layer: usize,
        target_slot: usize,
        rep: Address,
        rep_hops_from_query: u8,
    },
    /// Route Error (RERR): emitted when a ShortCut link fails, pruning `dead_edge`
    /// from Guru Knowledge along the reversed `RouteTaken` path.
    Rerr {
        dead_from: Address,
        dead_to: Address,
    },
    /// Phase 1 (Upward Invalidation): strips broken edge `(dead_from, dead_to)` from
    /// Guru Knowledge and invalidates dependent forwarders upward to the spanning bucket.
    TypeIHeal {
        dead_from: Address,
        dead_to: Address,
        affected_layer: usize,
        affected_slot: usize,
    },
    /// Phase 2a (Search Mode): emitted when the spanning bucket has no immediate bypass,
    /// searching nearby relays for an unbroken path into `(target_layer, target_slot)`.
    TypeIIaHeal {
        requester: Address,
        dead_from: Address,
        dead_to: Address,
        target_layer: usize,
        target_slot: usize,
    },
    /// Phase 2b (Resolution Mode): returned by a relay holding an intact detour into
    /// `(target_layer, target_slot)`, installing the new Forwarder chain back to `requester`.
    TypeIIbHeal {
        requester: Address,
        detour_rep: Address,
        target_layer: usize,
        target_slot: usize,
        hops_from_relay: u8,
    },
    /// Egress Route Repair (Step 1): 1-hop poll asking neighbors if they can reach `missing_next_hop`.
    EgressRepairPoll {
        requester: Address,
        missing_next_hop: Address,
    },
    /// Egress Route Repair (Step 2): affirmative reply from a 1-hop neighbor `detour_relay`.
    EgressRepairAck {
        requester: Address,
        detour_relay: Address,
        missing_next_hop: Address,
    },
    /// Egress Route Repair (Step 3): sent by destination back to `repair_node` to commit the detour.
    EgressPathUpdate {
        repair_node: Address,
        detour_relay: Address,
        missing_next_hop: Address,
    },
}

/// Parent Bundlphin frame transmitted *after* all of its sidecars.
#[derive(Debug, Clone)]
pub struct BundlphinHeader {
    pub id: BundlphinId,
    pub origin: Address,
    pub destination: Option<Address>,
    pub payload: Payload,
    pub requires_route_taken: bool,
    pub requires_source_route: bool,
    /// Tracks `(node, layer)` pairs that already bounced down to prevent loops.
    pub bounced_down_at: HashSet<(Address, usize)>,
    pub repaired_egress: bool,
}

/// Reassembled Bundlphin once all mandatory sidecars have arrived at the receiving node.
#[derive(Debug, Clone)]
pub struct ReassembledBundlphin {
    pub header: BundlphinHeader,
    pub route_taken: Option<RouteTakenSidecar>,
    pub source_route: Option<SourceRouteSidecar>,
    pub fyi: Option<FyiSidecar>,
    pub shortcut: Option<ShortCutSidecar>,
}

/// Explicit wire framing enforcing sidecar transmission prior to the parent Bundlphin.
#[derive(Debug, Clone)]
pub enum WireFrame {
    Sidecar(SidecarPacket),
    ParentBundlphin(BundlphinHeader),
}

/// One 1-hop physical transmission on the Undernet wire.
#[derive(Debug, Clone)]
pub struct Transmission {
    pub from: Address,
    pub to: Address,
    pub frame: WireFrame,
}

#[derive(Debug, Default, Clone)]
pub struct SimStats {
    pub sidecars_sent: usize,
    pub parents_sent: usize,
    pub parents_held_for_sidecar: usize,
    pub beacons_sent: usize,
    pub creqs_sent: usize,
    pub grafting_sent: usize,
    pub rreqs_sent: usize,
    pub rreps_sent: usize,
    pub joins_sent: usize,
    pub data_hops: usize,
    pub fyi_sent: usize,
    pub grreqs_sent: usize,
    pub shortcuts_created: usize,
    pub shortcuts_redirected: usize,
    pub rerrs_sent: usize,
    pub duplicate_deliveries_dropped: usize,
    pub type1_heals_sent: usize,
    pub type2a_heals_sent: usize,
    pub type2b_heals_sent: usize,
    pub egress_repairs_initiated: usize,
    pub egress_repairs_succeeded: usize,
    pub egress_path_updates_sent: usize,
}

#[derive(Debug)]
pub struct Node {
    pub addr: Address,
    pub line_pos: usize,
    pub physical_links: Vec<Address>,
    /// Guru Knowledge: capped at `MAX_GURU_NEIGHBORS` closest physical nodes.
    pub guru_knowledge: BTreeMap<Address, Vec<Address>>,
    /// `NUM_LAYERS` layers, 4 child slots per layer (tracks OTHER peers only).
    pub buckets: [[Rep; 4]; NUM_LAYERS],
    /// Seen `(parent_id, sidecar_id)` pairs for source-route deduplication.
    pub seen_sidecars: HashSet<(BundlphinId, BundlphinId)>,
    /// Seen flooded Bundlphin IDs (`Creq`, `BucketRreq`, `OverlayFlood`).
    pub seen_floods: HashSet<BundlphinId>,
    /// Prevents duplicate `BucketRreq` floods for the same `(layer, prefix, slot)`.
    pub pending_bucket_rreqs: HashSet<(usize, u16, usize)>,
    /// Deduplicates identical `GraftingInfo` snapshots sent to a peer.
    pub last_sent_grafting: BTreeMap<Address, Vec<(usize, usize, Address, u8)>>,
    /// Tracks 1-hop neighbors for which a `CREQ` discovery has already been initiated.
    pub creq_sent_to: HashSet<Address>,
    /// Sidecar reassembly buffers keyed by `parent_bundlphin`.
    pub pending_route_taken: BTreeMap<BundlphinId, RouteTakenSidecar>,
    pub pending_source_route: BTreeMap<BundlphinId, SourceRouteSidecar>,
    pub pending_fyi: BTreeMap<BundlphinId, FyiSidecar>,
    /// Parent Bundlphins held until all mandatory sidecars arrive.
    pub held_parents: BTreeMap<BundlphinId, (Address, BundlphinHeader)>,
    /// Received data Bundlphins.
    pub inbox: Vec<ReassembledBundlphin>,
    pub paused_bundlphins: Vec<ReassembledBundlphin>,
    pub pending_shortcut: BTreeMap<BundlphinId, ShortCutSidecar>,
    pub delivered_bundlphins: HashSet<BundlphinId>,
    pub pending_egress_repairs: BTreeMap<Address, Vec<ReassembledBundlphin>>,
}

impl Node {
    pub fn new(addr: Address, line_pos: usize) -> Self {
        Self {
            addr,
            line_pos,
            physical_links: Vec::new(),
            guru_knowledge: BTreeMap::new(),
            buckets: [[Rep::Unanchored; 4]; NUM_LAYERS],
            seen_sidecars: HashSet::new(),
            seen_floods: HashSet::new(),
            pending_bucket_rreqs: HashSet::new(),
            last_sent_grafting: BTreeMap::new(),
            creq_sent_to: HashSet::new(),
            pending_route_taken: BTreeMap::new(),
            pending_source_route: BTreeMap::new(),
            pending_fyi: BTreeMap::new(),
            held_parents: BTreeMap::new(),
            inbox: Vec::new(),
            paused_bundlphins: Vec::new(),
            pending_shortcut: BTreeMap::new(),
            delivered_bundlphins: HashSet::new(),
            pending_egress_repairs: BTreeMap::new(),
        }
    }

    /// Bottom-up structural anchoring check derived purely from bucket state:
    /// - At `L_MAX`: anchored if any `L_MAX` peer is tracked in `buckets[L_MAX]` or `guru_knowledge`.
    /// - At `layer < L_MAX`: anchored if at least one child slot at `layer + 1` is active.
    pub fn is_anchored_at(&self, layer: usize) -> bool {
        if layer == L_MAX {
            let my_prefix = bucket_prefix(self.addr, L_MAX);
            return self.buckets[L_MAX]
                .iter()
                .any(|&rep| !matches!(rep, Rep::Unanchored))
                || self
                    .guru_knowledge
                    .keys()
                    .any(|&peer| bucket_prefix(peer, L_MAX) == my_prefix);
        }
        self.buckets[layer + 1]
            .iter()
            .any(|&rep| !matches!(rep, Rep::Unanchored))
    }

    /// Builds a `GraftingInfo` payload for `peer` with strict Split-Horizon:
    /// never advertises a slot whose route passes through `peer`.
    fn compose_grafting_info(&self, peer: Address) -> Option<Payload> {
        let shared = deepest_shared_layer(self.addr, peer);
        let mut entries = Vec::new();

        for layer in 0..=shared {
            let my_slot = layer_digit(self.addr, layer);

            let my_slot_via_peer = self.buckets[layer][my_slot]
                .next_hop()
                .and_then(|nh| self.guru_knowledge.get(&nh))
                .map(|p| p.contains(&peer))
                .unwrap_or(false);

            if self.is_anchored_at(layer) && !my_slot_via_peer {
                entries.push((layer, my_slot, self.addr, 0));
            }

            for slot in 0..4 {
                if let Some(nh) = self.buckets[layer][slot].next_hop() {
                    if nh == peer
                        || self
                            .guru_knowledge
                            .get(&nh)
                            .map(|p| p.contains(&peer))
                            .unwrap_or(false)
                    {
                        continue;
                    }
                }
                match self.buckets[layer][slot] {
                    Rep::Unanchored => {}
                    Rep::Rep(rep) => {
                        let hops = self.hops_for_rep(Rep::Rep(rep));
                        if hops < usize::MAX {
                            entries.push((layer, slot, rep, hops as u8));
                        }
                    }
                    Rep::Forwarder { rep, hops, .. } => {
                        entries.push((layer, slot, rep, hops));
                    }
                }
            }
        }

        if entries.is_empty() {
            None
        } else {
            Some(Payload::GraftingInfo {
                sender: self.addr,
                entries,
            })
        }
    }

    /// Returns total hop distance from `self` to the target representative stored in `rep`.
    fn hops_for_rep(&self, rep: Rep) -> usize {
        match rep {
            Rep::Unanchored => usize::MAX,
            Rep::Rep(r) => self
                .guru_knowledge
                .get(&r)
                .map(|p| p.len() - 1)
                .unwrap_or(usize::MAX),
            Rep::Forwarder { hops, .. } => hops as usize,
        }
    }

    /// Learns or updates a physical path in Guru Knowledge, enforcing the neighbor cap.
    fn learn_guru_path(&mut self, path: &[Address]) -> Option<(Address, usize)> {
        if path.len() < 2 {
            return None;
        }
        let target = *path.last().unwrap();
        if target == self.addr {
            return None;
        }
        if !self.physical_links.contains(&path[1]) {
            return None;
        }

        let new_hops = path.len() - 1;

        let mut evicted: Option<Address> = None;
        if let Some(existing) = self.guru_knowledge.get(&target) {
            if new_hops >= existing.len() - 1 {
                return None;
            }
            self.guru_knowledge.insert(target, path.to_vec());
        } else if self.guru_knowledge.len() < MAX_GURU_NEIGHBORS {
            self.guru_knowledge.insert(target, path.to_vec());
        } else {
            let (&farthest_peer, farthest_path) = self
                .guru_knowledge
                .iter()
                .max_by_key(|(&peer, p)| (p.len(), peer))
                .unwrap();
            if new_hops >= farthest_path.len() - 1 {
                return None;
            }
            self.guru_knowledge.remove(&farthest_peer);
            self.guru_knowledge.insert(target, path.to_vec());
            evicted = Some(farthest_peer);
        }

        if let Some(gone) = evicted {
            for layer in 0..NUM_LAYERS {
                for slot in 0..4 {
                    if self.buckets[layer][slot] == Rep::Rep(gone) {
                        self.buckets[layer][slot] = Rep::Unanchored;
                    }
                }
            }
        }

        if bucket_prefix(target, L_MAX) == bucket_prefix(self.addr, L_MAX) {
            let slot = layer_digit(target, L_MAX);
            if matches!(self.buckets[L_MAX][slot], Rep::Unanchored) {
                self.buckets[L_MAX][slot] = Rep::Rep(target);
            }
        }
        for layer in 0..NUM_LAYERS {
            for slot in 0..4 {
                if let Rep::Forwarder { rep, .. } = self.buckets[layer][slot] {
                    if rep == target {
                        self.buckets[layer][slot] = Rep::Rep(rep);
                    }
                }
            }
        }

        Some((target, new_hops))
    }

    /// Extracts sub-paths from any `RouteTaken` sidecar (passive eavesdropping).
    fn eavesdrop_route_taken(&mut self, route_taken: &[Address]) -> Vec<(Address, usize)> {
        let mut learned = Vec::new();
        let Some(my_pos) = route_taken.iter().position(|&x| x == self.addr) else {
            return learned;
        };

        for end in (my_pos + 1)..route_taken.len() {
            let slice = &route_taken[my_pos..=end];
            if slice.len() - 1 <= MAX_GURU_NEIGHBORS {
                if let Some(info) = self.learn_guru_path(slice) {
                    learned.push(info);
                }
            }
        }

        for start in (0..my_pos).rev() {
            let mut rev_slice: Vec<Address> = route_taken[start..=my_pos].to_vec();
            rev_slice.reverse();
            if rev_slice.len() - 1 <= MAX_GURU_NEIGHBORS {
                if let Some(info) = self.learn_guru_path(&rev_slice) {
                    learned.push(info);
                }
            }
        }

        learned
    }

    fn has_all_mandatory_sidecars(&self, header: &BundlphinHeader) -> bool {
        let rt_ok =
            !header.requires_route_taken || self.pending_route_taken.contains_key(&header.id);
        let sr_ok =
            !header.requires_source_route || self.pending_source_route.contains_key(&header.id);
        rt_ok && sr_ok
    }

    fn take_reassembled(&mut self, header: BundlphinHeader) -> ReassembledBundlphin {
        let route_taken = self.pending_route_taken.remove(&header.id);
        let source_route = self.pending_source_route.remove(&header.id);
        let fyi = self.pending_fyi.remove(&header.id);
        let shortcut = self.pending_shortcut.remove(&header.id);
        ReassembledBundlphin {
            header,
            route_taken,
            source_route,
            fyi,
            shortcut,
        }
    }
}

#[derive(Debug)]
pub struct LinearNetwork {
    pub nodes: Vec<Node>,
    pub addr_to_pos: BTreeMap<Address, usize>,
    pub wire_queue: VecDeque<Transmission>,
    pub stats: SimStats,
    next_id: BundlphinId,
}

impl LinearNetwork {
    fn build_reverse_route(&self, taken: &[Address]) -> Vec<Address> {
        if taken.is_empty() {
            return Vec::new();
        }
        let mut rev = vec![*taken.last().unwrap()];
        for pair in taken.windows(2).rev() {
            let prev = pair[0];
            let curr = pair[1];
            let curr_idx = self.addr_to_pos[&curr];
            if let Some(path) = self.nodes[curr_idx].guru_knowledge.get(&prev) {
                for &hop in &path[1..] {
                    if let Some(existing_pos) = rev.iter().position(|&x| x == hop) {
                        rev.truncate(existing_pos + 1);
                    } else {
                        rev.push(hop);
                    }
                }
            } else if let Some(existing_pos) = rev.iter().position(|&x| x == prev) {
                rev.truncate(existing_pos + 1);
            } else {
                rev.push(prev);
            }
        }
        rev
    }

    /// Severs the bidirectional physical link `(a, b)` and initiates two-phase
    /// link failure healing (`Type I` upward invalidation -> `Type IIa` search -> `Type IIb` resolution).
    pub fn break_link_and_heal(&mut self, a: Address, b: Address) -> usize {
        let idx_a = self.addr_to_pos[&a];
        let idx_b = self.addr_to_pos[&b];
        self.nodes[idx_a].physical_links.retain(|&x| x != b);
        self.nodes[idx_b].physical_links.retain(|&x| x != a);

        // Purge `(a, b)` from `a`'s Guru Knowledge and find which bucket slot(s) broke.
        let mut broken_slots = Vec::new();
        for layer in 0..NUM_LAYERS {
            for slot in 0..4 {
                if let Some(nh) = self.nodes[idx_a].buckets[layer][slot].next_hop() {
                    let uses_dead = self.nodes[idx_a]
                        .guru_knowledge
                        .get(&nh)
                        .map(|p| {
                            p.windows(2)
                                .any(|w| (w[0] == a && w[1] == b) || (w[0] == b && w[1] == a))
                        })
                        .unwrap_or(nh == b);
                    if uses_dead {
                        self.nodes[idx_a].buckets[layer][slot] = Rep::Unanchored;
                        broken_slots.push((layer, slot));
                    }
                }
            }
        }
        self.nodes[idx_a].guru_knowledge.retain(|_, path| {
            !path
                .windows(2)
                .any(|w| (w[0] == a && w[1] == b) || (w[0] == b && w[1] == a))
        });

        // Emit `Type I` upward along intact physical neighbors of `a`.
        let links = self.nodes[idx_a].physical_links.clone();
        for (affected_layer, affected_slot) in broken_slots {
            for &nbr in &links {
                let id = self.alloc_id();
                let rt_id = self.alloc_id();
                let header = BundlphinHeader {
                    repaired_egress: false,
                    id,
                    origin: a,
                    destination: Some(nbr),
                    payload: Payload::TypeIHeal {
                        dead_from: a,
                        dead_to: b,
                        affected_layer,
                        affected_slot,
                    },
                    requires_route_taken: true,
                    requires_source_route: false,
                    bounced_down_at: HashSet::new(),
                };
                let rt = RouteTakenSidecar {
                    sidecar_id: rt_id,
                    parent_bundlphin: id,
                    route_taken: vec![a],
                };
                self.stats.type1_heals_sent += 1;
                self.transmit_bundlphin(a, nbr, header, Some(rt), None, None, None);
            }
        }

        self.drain_wire(100_000)
    }

    pub fn debug_state(&self, a: Address, b: Address) -> String {
        let ia = self.addr_to_pos[&a];
        let ib = self.addr_to_pos[&b];
        let paused: usize = self.nodes.iter().map(|n| n.paused_bundlphins.len()).sum();
        format!(
            "stats={:?} | node[{}].L0={:?} | node[{}].L_MAX={:?} | paused={}",
            self.stats, a, self.nodes[ia].buckets[0], b, self.nodes[ib].buckets[L_MAX], paused
        )
    }
    fn broadcast_overlay_flood(&mut self, origin: Address, joining_node: Address, layer: usize) {
        let idx = self.addr_to_pos[&origin];
        let flood_id = self.alloc_id();
        let rt_id = self.alloc_id();
        self.nodes[idx].seen_floods.insert(flood_id);
        let prefix = bucket_prefix(origin, layer);
        let links = self.nodes[idx].physical_links.clone();
        for nbr in links {
            let header = BundlphinHeader {
                repaired_egress: false,
                id: flood_id,
                origin,
                destination: None,
                payload: Payload::OverlayFlood {
                    joining_node,
                    layer,
                    bucket_prefix: prefix,
                },
                requires_route_taken: true,
                requires_source_route: false,
                bounced_down_at: HashSet::new(),
            };
            let rt = RouteTakenSidecar {
                sidecar_id: rt_id,
                parent_bundlphin: flood_id,
                route_taken: vec![origin],
            };
            self.transmit_bundlphin(origin, nbr, header, Some(rt), None, None, None);
        }
    }

    /// Builds a 63-node line with deterministically shuffled, non-topological addresses.
    pub fn new_shuffled_line(seed: u64) -> Self {
        let mut addrs: Vec<Address> = (0..=MAX_ADDR).collect();
        let mut state = seed;
        for i in (1..addrs.len()).rev() {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let j = (state as usize) % (i + 1);
            addrs.swap(i, j);
        }

        let mut nodes: Vec<Node> = addrs
            .iter()
            .enumerate()
            .map(|(pos, &addr)| Node::new(addr, pos))
            .collect();

        let mut addr_to_pos = BTreeMap::new();
        for (pos, node) in nodes.iter().enumerate() {
            addr_to_pos.insert(node.addr, pos);
        }

        for pos in 0..nodes.len() {
            if pos > 0 {
                let left = nodes[pos - 1].addr;
                nodes[pos].physical_links.push(left);
            }
            if pos + 1 < nodes.len() {
                let right = nodes[pos + 1].addr;
                nodes[pos].physical_links.push(right);
            }
        }

        Self {
            nodes,
            addr_to_pos,
            wire_queue: VecDeque::new(),
            stats: SimStats::default(),
            next_id: 1,
        }
    }

    /// Emits an upward `Join` Bundlphin for any `joining_addr`.
    pub fn emit_join_for(&mut self, joining_addr: Address) {
        let join_id = self.alloc_id();
        let rt_id = self.alloc_id();
        let target_layer = L_MAX - 1;
        let target_slot = layer_digit(joining_addr, target_layer);
        let mut pkt = ReassembledBundlphin {
            fyi: None,
            header: BundlphinHeader {
                repaired_egress: false,
                id: join_id,
                origin: joining_addr,
                destination: None,
                payload: Payload::Join {
                    joining_node: joining_addr,
                    target_layer,
                    target_slot,
                },
                requires_route_taken: true,
                requires_source_route: true,
                bounced_down_at: HashSet::new(),
            },
            route_taken: Some(RouteTakenSidecar {
                sidecar_id: rt_id,
                parent_bundlphin: join_id,
                route_taken: vec![joining_addr],
            }),
            source_route: None,
            shortcut: None,
        };
        self.stats.joins_sent += 1;
        self.forward_routed_bundlphin(joining_addr, &mut pkt);
    }

    /// Simulates a mobility event: disconnects `moving_addr` from its current neighbors
    /// (healing the old gap) and inserts `moving_addr` between `new_left` and `new_right`.
    pub fn relocate_node_on_line(
        &mut self,
        moving_addr: Address,
        new_left: Address,
        new_right: Address,
    ) -> usize {
        let old_pos = self.addr_to_pos[&moving_addr];
        let old_neighbors = self.nodes[old_pos].physical_links.clone();

        for &nbr in &old_neighbors {
            let idx = self.addr_to_pos[&nbr];
            self.nodes[idx].physical_links.retain(|&x| x != moving_addr);
        }
        if old_neighbors.len() == 2 {
            let a = old_neighbors[0];
            let b = old_neighbors[1];
            let idx_a = self.addr_to_pos[&a];
            let idx_b = self.addr_to_pos[&b];
            if !self.nodes[idx_a].physical_links.contains(&b) {
                self.nodes[idx_a].physical_links.push(b);
            }
            if !self.nodes[idx_b].physical_links.contains(&a) {
                self.nodes[idx_b].physical_links.push(a);
            }
        }

        let idx_l = self.addr_to_pos[&new_left];
        let idx_r = self.addr_to_pos[&new_right];
        self.nodes[idx_l].physical_links.retain(|&x| x != new_right);
        self.nodes[idx_r].physical_links.retain(|&x| x != new_left);
        self.nodes[idx_l].physical_links.push(moving_addr);
        self.nodes[idx_r].physical_links.push(moving_addr);
        self.nodes[old_pos].physical_links = vec![new_left, new_right];

        for node in &mut self.nodes {
            let valid_links: HashSet<Address> = node.physical_links.iter().copied().collect();
            node.creq_sent_to.retain(|x| valid_links.contains(x));
            node.last_sent_grafting.clear();
        }
        let valid_edges: HashSet<(Address, Address)> = self
            .nodes
            .iter()
            .flat_map(|n| n.physical_links.iter().map(move |&nbr| (n.addr, nbr)))
            .collect();

        for node in &mut self.nodes {
            node.guru_knowledge
                .retain(|_, path| path.windows(2).all(|w| valid_edges.contains(&(w[0], w[1]))));
            for layer in 0..NUM_LAYERS {
                for slot in 0..4 {
                    match node.buckets[layer][slot] {
                        Rep::Rep(r) if !node.guru_knowledge.contains_key(&r) => {
                            node.buckets[layer][slot] = Rep::Unanchored;
                        }
                        Rep::Forwarder { forwarder, .. }
                            if !node.guru_knowledge.contains_key(&forwarder) =>
                        {
                            node.buckets[layer][slot] = Rep::Unanchored;
                        }
                        _ => {}
                    }
                }
            }
        }

        let mut to_wake = vec![moving_addr, new_left, new_right];
        to_wake.extend(old_neighbors);
        to_wake.sort_unstable();
        to_wake.dedup();
        for addr in to_wake {
            self.boot_node(addr);
        }
        let heal_events = self.drain_wire(200_000);

        self.emit_join_for(moving_addr);
        heal_events + self.drain_wire(100_000)
    }

    pub fn new_1k_line() -> Self {
        let mut order = Vec::with_capacity((MAX_ADDR + 1) as usize);
        order.push(0);
        for addr in (1..=MAX_ADDR).rev() {
            order.push(addr);
        }

        let mut nodes: Vec<Node> = order
            .iter()
            .enumerate()
            .map(|(pos, &addr)| Node::new(addr, pos))
            .collect();

        let mut addr_to_pos = BTreeMap::new();
        for (pos, node) in nodes.iter().enumerate() {
            addr_to_pos.insert(node.addr, pos);
        }

        for pos in 0..nodes.len() {
            if pos > 0 {
                let left = nodes[pos - 1].addr;
                nodes[pos].physical_links.push(left);
            }
            if pos + 1 < nodes.len() {
                let right = nodes[pos + 1].addr;
                nodes[pos].physical_links.push(right);
            }
        }

        Self {
            nodes,
            addr_to_pos,
            wire_queue: VecDeque::new(),
            stats: SimStats::default(),
            next_id: 1,
        }
    }

    fn alloc_id(&mut self) -> BundlphinId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Enqueues any sidecars *before* the parent Bundlphin on the wire.
    pub fn transmit_bundlphin(
        &mut self,
        from: Address,
        to: Address,
        header: BundlphinHeader,
        route_taken: Option<RouteTakenSidecar>,
        source_route: Option<SourceRouteSidecar>,
        fyi: Option<FyiSidecar>,
        shortcut: Option<ShortCutSidecar>,
    ) {
        if let Some(rt) = route_taken {
            self.stats.sidecars_sent += 1;
            self.wire_queue.push_back(Transmission {
                from,
                to,
                frame: WireFrame::Sidecar(SidecarPacket {
                    sidecar_id: rt.sidecar_id,
                    parent_bundlphin: header.id,
                    payload: SidecarPayload::RouteTaken(rt),
                }),
            });
        }

        if let Some(sr) = source_route {
            self.stats.sidecars_sent += 1;
            self.wire_queue.push_back(Transmission {
                from,
                to,
                frame: WireFrame::Sidecar(SidecarPacket {
                    sidecar_id: sr.sidecar_id,
                    parent_bundlphin: header.id,
                    payload: SidecarPayload::SourceRoute(sr),
                }),
            });
        }

        if let Some(fyi_sc) = fyi {
            self.stats.sidecars_sent += 1;
            self.wire_queue.push_back(Transmission {
                from,
                to,
                frame: WireFrame::Sidecar(SidecarPacket {
                    sidecar_id: fyi_sc.sidecar_id,
                    parent_bundlphin: header.id,
                    payload: SidecarPayload::Fyi(fyi_sc),
                }),
            });
        }

        if let Some(sc) = shortcut {
            self.stats.sidecars_sent += 1;
            self.wire_queue.push_back(Transmission {
                from,
                to,
                frame: WireFrame::Sidecar(SidecarPacket {
                    sidecar_id: sc.sidecar_id,
                    parent_bundlphin: header.id,
                    payload: SidecarPayload::ShortCut(sc),
                }),
            });
        }

        self.stats.parents_sent += 1;
        self.wire_queue.push_back(Transmission {
            from,
            to,
            frame: WireFrame::ParentBundlphin(header),
        });
    }

    pub fn boot_node(&mut self, addr: Address) {
        let idx = self.addr_to_pos[&addr];
        let links = self.nodes[idx].physical_links.clone();
        let id = self.alloc_id();

        for nbr in links {
            self.stats.beacons_sent += 1;
            let header = BundlphinHeader {
                repaired_egress: false,
                id,
                origin: addr,
                destination: Some(nbr),
                payload: Payload::Beacon,
                requires_route_taken: false,
                requires_source_route: false,
                bounced_down_at: HashSet::new(),
            };
            self.transmit_bundlphin(addr, nbr, header, None, None, None, None);
        }
    }

    pub fn run_actual_bootstrap(&mut self) -> usize {
        for addr in 1..=MAX_ADDR {
            self.boot_node(addr);
        }
        let phase1_events = self.drain_wire(200_000);

        self.boot_node(0);
        let phase2_events = self.drain_wire(200_000);

        self.emit_join_from_0();
        let phase3_events = self.drain_wire(200_000);

        phase1_events + phase2_events + phase3_events
    }

    pub fn emit_join_from_0(&mut self) {
        self.emit_join_for(0);
    }

    pub fn send_data(&mut self, origin: Address, destination: Address, text: &str) -> usize {
        let id = self.alloc_id();
        let rt_id = self.alloc_id();
        let mut pkt = ReassembledBundlphin {
            shortcut: None,
            fyi: None,
            header: BundlphinHeader {
                repaired_egress: false,
                id,
                origin,
                destination: Some(destination),
                payload: Payload::Data {
                    text: text.to_string(),
                },
                requires_route_taken: true,
                requires_source_route: true,
                bounced_down_at: HashSet::new(),
            },
            route_taken: Some(RouteTakenSidecar {
                sidecar_id: rt_id,
                parent_bundlphin: id,
                route_taken: vec![origin],
            }),
            source_route: None,
        };
        self.forward_routed_bundlphin(origin, &mut pkt);
        self.drain_wire(200_000)
    }

    fn handle_transmission(&mut self, tx: Transmission) {
        let rx_idx = self.addr_to_pos[&tx.to];
        let rx_addr = tx.to;

        match tx.frame {
            WireFrame::Sidecar(sc) => {
                match sc.payload {
                    SidecarPayload::ShortCut(sc) => {
                        self.nodes[rx_idx]
                            .pending_shortcut
                            .insert(sc.parent_bundlphin, sc);
                    }

                    SidecarPayload::Fyi(fyi) => {
                        self.nodes[rx_idx]
                            .pending_fyi
                            .insert(sc.parent_bundlphin, fyi);
                    }
                    SidecarPayload::RouteTaken(rt) => {
                        self.nodes[rx_idx]
                            .pending_route_taken
                            .insert(sc.parent_bundlphin, rt);
                    }
                    SidecarPayload::SourceRoute(sr) => {
                        self.nodes[rx_idx]
                            .pending_source_route
                            .insert(sc.parent_bundlphin, sr);
                    }
                }

                if let Some((_, held_header)) =
                    self.nodes[rx_idx].held_parents.get(&sc.parent_bundlphin)
                {
                    if self.nodes[rx_idx].has_all_mandatory_sidecars(held_header) {
                        let (orig_from, header) = self.nodes[rx_idx]
                            .held_parents
                            .remove(&sc.parent_bundlphin)
                            .unwrap();
                        let reassembled = self.nodes[rx_idx].take_reassembled(header);
                        self.process_reassembled_bundlphin(orig_from, rx_addr, reassembled);
                    }
                }
            }

            WireFrame::ParentBundlphin(header) => {
                if !self.nodes[rx_idx].has_all_mandatory_sidecars(&header) {
                    self.stats.parents_held_for_sidecar += 1;
                    self.nodes[rx_idx]
                        .held_parents
                        .insert(header.id, (tx.from, header));
                    return;
                }
                let reassembled = self.nodes[rx_idx].take_reassembled(header);
                self.process_reassembled_bundlphin(tx.from, rx_addr, reassembled);
            }
        }
    }

    fn process_reassembled_bundlphin(
        &mut self,
        from_addr: Address,
        rx_addr: Address,
        mut pkt: ReassembledBundlphin,
    ) {
        let rx_idx = self.addr_to_pos[&rx_addr];

        let was_anchored = self.nodes[rx_idx].is_anchored_at(0);
        if let Some(ref mut rt) = pkt.route_taken {
            if rt.route_taken.last() != Some(&rx_addr) {
                rt.route_taken.push(rx_addr);
            }
            let newly_learned = self.nodes[rx_idx].eavesdrop_route_taken(&rt.route_taken);
            for (peer, _hops) in newly_learned {
                self.on_new_guru_peer(rx_addr, peer);
            }
        }
        if !was_anchored && self.nodes[rx_idx].is_anchored_at(0) {
            let peers: Vec<Address> = self.nodes[rx_idx].guru_knowledge.keys().copied().collect();
            for peer in peers {
                self.send_grafting_info(rx_addr, peer);
            }
        }

        match pkt.header.payload.clone() {
            Payload::TypeIHeal {
                dead_from,
                dead_to,
                affected_layer,
                affected_slot,
            } => {
                // 1. Strip any Guru Knowledge path using `(dead_from, dead_to)` and invalidate
                //    dependent bucket entries at `rx_addr`.
                let mut invalidated_here = false;
                for layer in 0..NUM_LAYERS {
                    for slot in 0..4 {
                        if let Some(nh) = self.nodes[rx_idx].buckets[layer][slot].next_hop() {
                            let uses_dead = self.nodes[rx_idx]
                                .guru_knowledge
                                .get(&nh)
                                .map(|p| {
                                    p.windows(2).any(|w| {
                                        (w[0] == dead_from && w[1] == dead_to)
                                            || (w[0] == dead_to && w[1] == dead_from)
                                    })
                                })
                                .unwrap_or(nh == dead_to || nh == dead_from);
                            if uses_dead {
                                self.nodes[rx_idx].buckets[layer][slot] = Rep::Unanchored;
                                invalidated_here = true;
                            }
                        }
                    }
                }
                self.nodes[rx_idx].guru_knowledge.retain(|_, path| {
                    !path.windows(2).any(|w| {
                        (w[0] == dead_from && w[1] == dead_to)
                            || (w[0] == dead_to && w[1] == dead_from)
                    })
                });

                // 2. If `rx_addr` had a broken entry (or is the spanning parent of `dead_from`),
                //    enter Phase 2a (`TypeIIaHeal` Search Mode) to find a detour around the break.
                if invalidated_here
                    || matches!(
                        self.nodes[rx_idx].buckets[affected_layer][affected_slot],
                        Rep::Unanchored
                    )
                {
                    let rreq_id = self.alloc_id();
                    let rt_id = self.alloc_id();
                    self.nodes[rx_idx].seen_floods.insert(rreq_id);
                    let links = self.nodes[rx_idx].physical_links.clone();
                    for nbr in links {
                        self.stats.type2a_heals_sent += 1;
                        let header = BundlphinHeader {
                            repaired_egress: false,
                            id: rreq_id,
                            origin: rx_addr,
                            destination: None,
                            payload: Payload::TypeIIaHeal {
                                requester: rx_addr,
                                dead_from,
                                dead_to,
                                target_layer: affected_layer,
                                target_slot: affected_slot,
                            },
                            requires_route_taken: true,
                            requires_source_route: false,
                            bounced_down_at: HashSet::new(),
                        };
                        let rt = RouteTakenSidecar {
                            sidecar_id: rt_id,
                            parent_bundlphin: rreq_id,
                            route_taken: vec![rx_addr],
                        };
                        self.transmit_bundlphin(rx_addr, nbr, header, Some(rt), None, None, None);
                    }
                }
            }

            Payload::TypeIIaHeal {
                requester,
                dead_from,
                dead_to,
                target_layer,
                target_slot,
            } => {
                if !self.nodes[rx_idx].seen_floods.insert(pkt.header.id) {
                    return;
                }
                let rt = pkt
                    .route_taken
                    .as_ref()
                    .expect("Mandatory RouteTaken missing");

                // Check if `rx_addr` holds an intact, loop-free route for `(target_layer, target_slot)`
                // that does not pass through `(dead_from, dead_to)` or `requester`.
                let candidate_rep = self.nodes[rx_idx].buckets[target_layer][target_slot];
                let valid_detour = match candidate_rep {
                    Rep::Unanchored => None,
                    Rep::Rep(r)
                        if r != requester
                            && r != dead_from
                            && r != dead_to
                            && self.nodes[rx_idx].guru_knowledge.contains_key(&r) =>
                    {
                        let hops = (self.nodes[rx_idx].guru_knowledge[&r].len() - 1) as u8;
                        Some((r, hops))
                    }
                    Rep::Forwarder {
                        rep,
                        forwarder,
                        hops,
                    } if rep != requester
                        && forwarder != requester
                        && forwarder != dead_from
                        && forwarder != dead_to
                        && self.nodes[rx_idx].guru_knowledge.contains_key(&forwarder) =>
                    {
                        Some((rep, hops))
                    }
                    _ => None,
                };

                if let Some((detour_rep, hops_from_relay)) = valid_detour {
                    // Phase 2b (`TypeIIbHeal` Resolution Mode): send detour back down reversed `RouteTaken`.
                    let mut rev_route = rt.route_taken.clone();
                    rev_route.reverse();
                    let rep_id = self.alloc_id();
                    let rt_id = self.alloc_id();
                    let sr_id = self.alloc_id();
                    let mut reply = ReassembledBundlphin {
                        header: BundlphinHeader {
                            repaired_egress: false,
                            id: rep_id,
                            origin: rx_addr,
                            destination: Some(requester),
                            payload: Payload::TypeIIbHeal {
                                requester,
                                detour_rep,
                                target_layer,
                                target_slot,
                                hops_from_relay,
                            },
                            requires_route_taken: true,
                            requires_source_route: true,
                            bounced_down_at: HashSet::new(),
                        },
                        route_taken: Some(RouteTakenSidecar {
                            sidecar_id: rt_id,
                            parent_bundlphin: rep_id,
                            route_taken: vec![rx_addr],
                        }),
                        source_route: Some(SourceRouteSidecar {
                            sidecar_id: sr_id,
                            parent_bundlphin: rep_id,
                            route: rev_route,
                        }),
                        fyi: None,
                        shortcut: None,
                    };
                    self.stats.type2b_heals_sent += 1;
                    self.transmit_next_source_hop(rx_addr, &mut reply);
                } else if rt.route_taken.len() <= 6 {
                    // Bounded local search horizon (<= 6 hops) so Search Mode never floods the whole network.
                    let links = self.nodes[rx_idx].physical_links.clone();
                    for nbr in links {
                        if nbr != from_addr {
                            self.stats.type2a_heals_sent += 1;
                            self.transmit_bundlphin(
                                rx_addr,
                                nbr,
                                pkt.header.clone(),
                                pkt.route_taken.clone(),
                                None,
                                None,
                                None,
                            );
                        }
                    }
                }
            }

            Payload::TypeIIbHeal {
                requester,
                detour_rep,
                target_layer,
                target_slot,
                hops_from_relay,
            } => {
                // Every relay along the Resolution Mode path installs the detour Forwarder!
                let full_taken = &pkt.route_taken.as_ref().unwrap().route_taken;
                if let Some(my_pos) = full_taken.iter().position(|&x| x == rx_addr) {
                    if let Some(&best_fwd) = full_taken[..my_pos]
                        .iter()
                        .find(|&&cand| self.nodes[rx_idx].guru_knowledge.contains_key(&cand))
                    {
                        let hops_to_fwd =
                            (self.nodes[rx_idx].guru_knowledge[&best_fwd].len() - 1) as u8;
                        let fwd_pos = full_taken.iter().position(|&x| x == best_fwd).unwrap() as u8;
                        let total_hops = hops_to_fwd + fwd_pos + hops_from_relay;

                        self.nodes[rx_idx].buckets[target_layer][target_slot] =
                            if self.nodes[rx_idx].guru_knowledge.contains_key(&detour_rep) {
                                Rep::Rep(detour_rep)
                            } else {
                                Rep::Forwarder {
                                    rep: detour_rep,
                                    forwarder: best_fwd,
                                    hops: total_hops,
                                }
                            };
                    }
                }

                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }
                let _ = requester;
            }
            Payload::EgressRepairPoll {
                requester,
                missing_next_hop,
            } => {
                if self.nodes[rx_idx]
                    .physical_links
                    .contains(&missing_next_hop)
                {
                    let ack_id = self.alloc_id();
                    let rt_id = self.alloc_id();
                    let sr_id = self.alloc_id();
                    let rev_route = self.build_reverse_route(&[requester, rx_addr]);
                    let mut ack = ReassembledBundlphin {
                        header: BundlphinHeader {
                            id: ack_id,
                            origin: rx_addr,
                            destination: Some(requester),
                            payload: Payload::EgressRepairAck {
                                requester,
                                detour_relay: rx_addr,
                                missing_next_hop,
                            },
                            requires_route_taken: true,
                            requires_source_route: true,
                            bounced_down_at: HashSet::new(),
                            repaired_egress: false,
                        },
                        route_taken: Some(RouteTakenSidecar {
                            sidecar_id: rt_id,
                            parent_bundlphin: ack_id,
                            route_taken: vec![rx_addr],
                        }),
                        source_route: Some(SourceRouteSidecar {
                            sidecar_id: sr_id,
                            parent_bundlphin: ack_id,
                            route: rev_route,
                        }),
                        fyi: None,
                        shortcut: None,
                    };
                    self.transmit_next_source_hop(rx_addr, &mut ack);
                }
            }

            Payload::EgressRepairAck {
                requester,
                detour_relay,
                missing_next_hop,
            } => {
                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }
                if rx_addr == requester {
                    if let Some(waiting) = self.nodes[rx_idx]
                        .pending_egress_repairs
                        .remove(&missing_next_hop)
                    {
                        self.stats.egress_repairs_succeeded += 1;
                        for mut held in waiting {
                            if let Some(ref mut sr) = held.source_route {
                                sr.route = vec![rx_addr, detour_relay, missing_next_hop];
                            }
                            held.header.repaired_egress = true;
                            self.transmit_next_source_hop(rx_addr, &mut held);
                        }
                    }
                }
            }

            Payload::EgressPathUpdate {
                repair_node,
                detour_relay,
                missing_next_hop,
            } => {
                if rx_addr == repair_node {
                    self.nodes[rx_idx].guru_knowledge.insert(
                        missing_next_hop,
                        vec![repair_node, detour_relay, missing_next_hop],
                    );
                }
                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }
            }

            Payload::Data { .. } => {
                self.stats.data_hops += 1;
                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }

                if pkt.header.destination == Some(rx_addr) {
                    if !self.nodes[rx_idx]
                        .delivered_bundlphins
                        .insert(pkt.header.id)
                    {
                        self.stats.duplicate_deliveries_dropped += 1;
                        return;
                    }
                    if pkt.header.repaired_egress {
                        let taken = &pkt.route_taken.as_ref().unwrap().route_taken;
                        if taken.len() >= 3 {
                            let repair_node = taken[taken.len() - 3];
                            let detour_relay = taken[taken.len() - 2];
                            let rev_route = vec![rx_addr, detour_relay, repair_node];
                            let upd_id = self.alloc_id();
                            let rt_id = self.alloc_id();
                            let sr_id = self.alloc_id();
                            let mut upd = ReassembledBundlphin {
                                header: BundlphinHeader {
                                    id: upd_id,
                                    origin: rx_addr,
                                    destination: Some(repair_node),
                                    payload: Payload::EgressPathUpdate {
                                        repair_node,
                                        detour_relay,
                                        missing_next_hop: rx_addr,
                                    },
                                    requires_route_taken: true,
                                    requires_source_route: true,
                                    bounced_down_at: HashSet::new(),
                                    repaired_egress: false,
                                },
                                route_taken: Some(RouteTakenSidecar {
                                    sidecar_id: rt_id,
                                    parent_bundlphin: upd_id,
                                    route_taken: vec![rx_addr],
                                }),
                                source_route: Some(SourceRouteSidecar {
                                    sidecar_id: sr_id,
                                    parent_bundlphin: upd_id,
                                    route: rev_route,
                                }),
                                fyi: None,
                                shortcut: None,
                            };
                            self.stats.egress_path_updates_sent += 1;
                            self.transmit_next_source_hop(rx_addr, &mut upd);
                        }
                    }
                    if let Some(fyi) = pkt.fyi.clone() {
                        let pupil = pkt.header.origin;
                        let target_layer = deepest_shared_layer(pupil, fyi.query_address);
                        let target_slot = layer_digit(rx_addr, target_layer);
                        let rep = self.nodes[rx_idx].buckets[target_layer][target_slot]
                            .representative()
                            .unwrap_or(rx_addr);

                        let rev_route = self
                            .build_reverse_route(&pkt.route_taken.as_ref().unwrap().route_taken);

                        let grreq_id = self.alloc_id();
                        let rt_id = self.alloc_id();
                        let sr_id = self.alloc_id();
                        let mut grreq = ReassembledBundlphin {
                            shortcut: None,
                            header: BundlphinHeader {
                                repaired_egress: false,
                                id: grreq_id,
                                origin: rx_addr,
                                destination: Some(pupil),
                                payload: Payload::Grreq {
                                    pupil_address: pupil,
                                    query_address: fyi.query_address,
                                    target_layer,
                                    target_slot,
                                    rep,
                                    rep_hops_from_query: fyi.distance_to_target,
                                },
                                requires_route_taken: true,
                                requires_source_route: true,
                                bounced_down_at: HashSet::new(),
                            },
                            route_taken: Some(RouteTakenSidecar {
                                sidecar_id: rt_id,
                                parent_bundlphin: grreq_id,
                                route_taken: vec![rx_addr],
                            }),
                            source_route: Some(SourceRouteSidecar {
                                sidecar_id: sr_id,
                                parent_bundlphin: grreq_id,
                                route: rev_route,
                            }),
                            fyi: None,
                        };
                        self.stats.grreqs_sent += 1;
                        self.transmit_next_source_hop(rx_addr, &mut grreq);
                    }

                    self.nodes[rx_idx].inbox.push(pkt);
                } else {
                    let dst = pkt.header.destination.unwrap();
                    let shared = deepest_shared_layer(rx_addr, dst);
                    let slot = layer_digit(dst, shared);
                    if let Rep::Forwarder { hops, .. } = self.nodes[rx_idx].buckets[shared][slot] {
                        if let Some((&farthest_peer, path)) = self.nodes[rx_idx]
                            .guru_knowledge
                            .iter()
                            .filter(|(&p, _)| p != pkt.header.origin && p != rx_addr)
                            .max_by_key(|(_, p)| p.len())
                        {
                            let stride = (path.len() - 1) as u8;
                            if stride > 1 && hops > stride {
                                let est_dist = hops - stride;
                                let should_attach = match &pkt.fyi {
                                    None => true,
                                    Some(existing) => est_dist < existing.distance_to_target,
                                };
                                if should_attach {
                                    let fyi_id = self.alloc_id();
                                    pkt.fyi = Some(FyiSidecar {
                                        sidecar_id: fyi_id,
                                        parent_bundlphin: pkt.header.id,
                                        query_address: farthest_peer,
                                        distance_to_target: est_dist,
                                    });
                                    self.stats.fyi_sent += 1;
                                }
                            }
                        }
                    }

                    self.forward_routed_bundlphin(rx_addr, &mut pkt);
                }
            }
            Payload::Rerr { dead_from, dead_to } => {
                // Purge any Guru Knowledge path traversing the broken edge `(dead_from, dead_to)`.
                self.nodes[rx_idx].guru_knowledge.retain(|_, path| {
                    !path.windows(2).any(|w| {
                        (w[0] == dead_from && w[1] == dead_to)
                            || (w[0] == dead_to && w[1] == dead_from)
                    })
                });
                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }
            }

            Payload::Grreq {
                pupil_address,
                query_address,
                target_layer,
                target_slot,
                rep,
                rep_hops_from_query,
            } => {
                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }
                if rx_addr == pupil_address {
                    let best_fwd = if self.nodes[rx_idx]
                        .guru_knowledge
                        .contains_key(&query_address)
                    {
                        Some((query_address, rep_hops_from_query))
                    } else {
                        pkt.route_taken.as_ref().and_then(|rt| {
                            rt.route_taken
                                .iter()
                                .filter(|&&cand| {
                                    cand != rx_addr
                                        && self.nodes[rx_idx].guru_knowledge.contains_key(&cand)
                                })
                                .max_by_key(|&&cand| self.nodes[rx_idx].guru_knowledge[&cand].len())
                                .map(|&fwd| {
                                    let fwd_pos =
                                        rt.route_taken.iter().position(|&x| x == fwd).unwrap();
                                    (fwd, (fwd_pos as u8) + rep_hops_from_query)
                                })
                        })
                    };

                    if let Some((fwd, rem_hops)) = best_fwd {
                        let hops_to_fwd = (self.nodes[rx_idx].guru_knowledge[&fwd].len() - 1) as u8;
                        let target_rep = if rep == rx_addr {
                            pkt.header.origin
                        } else {
                            rep
                        };
                        self.nodes[rx_idx].buckets[target_layer][target_slot] = Rep::Forwarder {
                            rep: target_rep,
                            forwarder: fwd,
                            hops: hops_to_fwd + rem_hops,
                        };
                    }
                }
            }

            Payload::Beacon => {
                let was_anchored = self.nodes[rx_idx].is_anchored_at(0);
                let learned = self.nodes[rx_idx].learn_guru_path(&[rx_addr, from_addr]);
                if let Some((peer, _)) = learned {
                    self.on_new_guru_peer(rx_addr, peer);
                }
                if !was_anchored && self.nodes[rx_idx].is_anchored_at(0) {
                    let peers: Vec<Address> =
                        self.nodes[rx_idx].guru_knowledge.keys().copied().collect();
                    for peer in peers {
                        self.send_grafting_info(rx_addr, peer);
                    }
                }

                if self.nodes[rx_idx].creq_sent_to.insert(from_addr) {
                    let creq_id = self.alloc_id();
                    let rt_id = self.alloc_id();
                    self.nodes[rx_idx].seen_floods.insert(creq_id);
                    let links = self.nodes[rx_idx].physical_links.clone();
                    for nbr in links {
                        self.stats.creqs_sent += 1;
                        let header = BundlphinHeader {
                            repaired_egress: false,
                            id: creq_id,
                            origin: rx_addr,
                            destination: Some(from_addr),
                            payload: Payload::Creq {
                                origin: rx_addr,
                                target: from_addr,
                                max_hops: MAX_GURU_NEIGHBORS,
                            },
                            requires_route_taken: true,
                            requires_source_route: false,
                            bounced_down_at: HashSet::new(),
                        };
                        let rt = RouteTakenSidecar {
                            sidecar_id: rt_id,
                            parent_bundlphin: creq_id,
                            route_taken: vec![rx_addr],
                        };
                        self.transmit_bundlphin(rx_addr, nbr, header, Some(rt), None, None, None);
                    }
                }
            }

            Payload::Creq {
                origin,
                target,
                max_hops,
            } => {
                if !self.nodes[rx_idx].seen_floods.insert(pkt.header.id) {
                    return;
                }
                let rt = pkt
                    .route_taken
                    .as_ref()
                    .expect("Mandatory RouteTaken missing");
                let hops_taken = rt.route_taken.len() - 1;

                if rx_addr == target {
                    let has_direct_to_origin = self.nodes[rx_idx].physical_links.contains(&origin);
                    if has_direct_to_origin
                        && !rt
                            .route_taken
                            .windows(2)
                            .any(|w| w[0] == origin && w[1] == target)
                    {
                        self.stats.creqs_sent += 1;
                        self.transmit_bundlphin(
                            rx_addr,
                            origin,
                            pkt.header.clone(),
                            pkt.route_taken.clone(),
                            None,
                            None,
                            None,
                        );
                    }
                    let rev_route = if has_direct_to_origin {
                        vec![rx_addr, origin]
                    } else {
                        self.build_reverse_route(&rt.route_taken)
                    };
                    let reply_id = self.alloc_id();
                    let rt_id = self.alloc_id();
                    let sr_id = self.alloc_id();
                    let entries = match self.nodes[rx_idx].compose_grafting_info(origin) {
                        Some(Payload::GraftingInfo { entries, .. }) => entries,
                        _ => Vec::new(),
                    };
                    let mut reply = ReassembledBundlphin {
                        fyi: None,
                        shortcut: None,
                        header: BundlphinHeader {
                            repaired_egress: false,
                            id: reply_id,
                            origin: rx_addr,
                            destination: Some(origin),
                            payload: Payload::GraftingInfo {
                                sender: rx_addr,
                                entries,
                            },
                            requires_route_taken: true,
                            requires_source_route: true,
                            bounced_down_at: HashSet::new(),
                        },
                        route_taken: Some(RouteTakenSidecar {
                            sidecar_id: rt_id,
                            parent_bundlphin: reply_id,
                            route_taken: vec![rx_addr],
                        }),
                        source_route: Some(SourceRouteSidecar {
                            sidecar_id: sr_id,
                            parent_bundlphin: reply_id,
                            route: rev_route,
                        }),
                    };
                    self.transmit_next_source_hop(rx_addr, &mut reply);
                } else if hops_taken < max_hops {
                    let links = self.nodes[rx_idx].physical_links.clone();
                    for nbr in links {
                        if nbr != from_addr {
                            self.stats.creqs_sent += 1;
                            self.transmit_bundlphin(
                                rx_addr,
                                nbr,
                                pkt.header.clone(),
                                pkt.route_taken.clone(),
                                None,
                                None,
                                None,
                            );
                        }
                    }
                }
            }

            Payload::GraftingInfo { sender, entries } => {
                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }

                let sender_idx = self.addr_to_pos[&sender];
                if !self.nodes[sender_idx].is_anchored_at(0) {
                    return;
                }

                let Some(hop_to_sender) = self.nodes[rx_idx]
                    .guru_knowledge
                    .get(&sender)
                    .map(|p| p.len() - 1)
                else {
                    return;
                };

                let shared = deepest_shared_layer(rx_addr, sender);
                let mut updated_any = false;
                let mut merge_targets: Vec<Address> = Vec::new();

                for (layer, slot, rep, sender_hops) in entries {
                    if layer > shared || rep == rx_addr {
                        continue;
                    }

                    // Within our own bucket slot (`slot == layer_digit(rx_addr, layer)`),
                    // only accept a representative with a strictly lower address (`rep < rx_addr`)
                    // so paths form a monotonic DAG toward the lowest-ID anchor (preventing 15 <-> 14 loops).
                    if layer < L_MAX && slot == layer_digit(rx_addr, layer) {
                        if rep > rx_addr {
                            continue;
                        }
                        if matches!(self.nodes[rx_idx].buckets[layer][slot], Rep::Unanchored)
                            && self.nodes[rx_idx].is_anchored_at(0)
                        {
                            merge_targets.push(rep);
                        }
                    }

                    let current = self.nodes[rx_idx].buckets[layer][slot];
                    let total_hops = hop_to_sender + (sender_hops as usize);
                    let cur_hops = self.nodes[rx_idx].hops_for_rep(current);
                    let cur_fwd_hops = current
                        .next_hop()
                        .and_then(|f| self.nodes[rx_idx].guru_knowledge.get(&f))
                        .map(|p| p.len() - 1)
                        .unwrap_or(0);

                    let improve = match current {
                        Rep::Unanchored => true,
                        Rep::Rep(_) | Rep::Forwarder { .. } => {
                            total_hops < cur_hops
                                || (total_hops == cur_hops && hop_to_sender > cur_fwd_hops)
                        }
                    };

                    if improve {
                        let new_rep = if self.nodes[rx_idx].guru_knowledge.contains_key(&rep) {
                            Rep::Rep(rep)
                        } else {
                            Rep::Forwarder {
                                rep,
                                forwarder: sender,
                                hops: total_hops.min(u8::MAX as usize) as u8,
                            }
                        };
                        if new_rep != current {
                            self.nodes[rx_idx].buckets[layer][slot] = new_rep;
                            updated_any = true;
                        }
                    }
                }

                if updated_any {
                    let neighbors = self.nodes[rx_idx].physical_links.clone();
                    for nbr in neighbors {
                        if nbr != from_addr {
                            self.send_grafting_info(rx_addr, nbr);
                        }
                    }
                }

                merge_targets.sort_unstable();
                merge_targets.dedup();
                for target_rep in merge_targets {
                    self.emit_join_to(rx_addr, target_rep);
                }
            }

            Payload::BucketRreq {
                origin,
                target_layer,
                target_prefix,
                target_slot,
            } => {
                if !self.nodes[rx_idx].seen_floods.insert(pkt.header.id) {
                    return;
                }
                let rt = pkt
                    .route_taken
                    .as_ref()
                    .expect("Mandatory RouteTaken missing");
                let matches_bucket = rx_addr != origin
                    && bucket_prefix(rx_addr, target_layer) == target_prefix
                    && layer_digit(rx_addr, target_layer) == target_slot;

                if matches_bucket {
                    let rev_route = self.build_reverse_route(&rt.route_taken);
                    let rep_id = self.alloc_id();
                    let rt_id = self.alloc_id();
                    let sr_id = self.alloc_id();
                    let mut rrep = ReassembledBundlphin {
                        shortcut: None,
                        fyi: None,
                        header: BundlphinHeader {
                            repaired_egress: false,
                            id: rep_id,
                            origin: rx_addr,
                            destination: Some(origin),
                            payload: Payload::BucketRrep {
                                rep: rx_addr,
                                target_layer,
                                target_prefix,
                                target_slot,
                            },
                            requires_route_taken: true,
                            requires_source_route: true,
                            bounced_down_at: HashSet::new(),
                        },
                        route_taken: Some(RouteTakenSidecar {
                            sidecar_id: rt_id,
                            parent_bundlphin: rep_id,
                            route_taken: vec![rx_addr],
                        }),
                        source_route: Some(SourceRouteSidecar {
                            sidecar_id: sr_id,
                            parent_bundlphin: rep_id,
                            route: rev_route,
                        }),
                    };
                    self.stats.rreps_sent += 1;
                    self.transmit_next_source_hop(rx_addr, &mut rrep);
                } else {
                    let links = self.nodes[rx_idx].physical_links.clone();
                    for nbr in links {
                        if nbr != from_addr {
                            self.stats.rreqs_sent += 1;
                            self.transmit_bundlphin(
                                rx_addr,
                                nbr,
                                pkt.header.clone(),
                                pkt.route_taken.clone(),
                                None,
                                None,
                                None,
                            );
                        }
                    }
                }
            }

            Payload::BucketRrep {
                rep,
                target_layer,
                target_prefix,
                target_slot,
            } => {
                let held_visited: HashSet<Address> = self.nodes[rx_idx]
                    .paused_bundlphins
                    .iter()
                    .filter_map(|p| p.route_taken.as_ref())
                    .flat_map(|rt| rt.route_taken.iter().copied())
                    .filter(|&n| n != rx_addr)
                    .collect();

                let is_waiting = self.nodes[rx_idx].pending_bucket_rreqs.contains(&(
                    target_layer,
                    target_prefix,
                    target_slot,
                ));

                let mut accepted_for_paused = false;

                if bucket_prefix(rx_addr, target_layer) == target_prefix || is_waiting {
                    let (install_layer, install_slot) =
                        if bucket_prefix(rx_addr, target_layer) == target_prefix {
                            (target_layer, target_slot)
                        } else {
                            let s = deepest_shared_layer(rx_addr, rep);
                            (s, layer_digit(rep, s))
                        };

                    let full_taken = &pkt.route_taken.as_ref().unwrap().route_taken;
                    if let Some(my_pos) = full_taken.iter().position(|&x| x == rx_addr) {
                        if let Some(&best_fwd) = full_taken[..my_pos].iter().find(|&&cand| {
                            self.nodes[rx_idx]
                                .guru_knowledge
                                .get(&cand)
                                .map(|path| !path[1..].iter().any(|h| held_visited.contains(h)))
                                .unwrap_or(false)
                        }) {
                            let hops_to_fwd =
                                self.nodes[rx_idx].guru_knowledge[&best_fwd].len() - 1;
                            let fwd_pos = full_taken.iter().position(|&x| x == best_fwd).unwrap();
                            let total_hops = hops_to_fwd + fwd_pos;

                            let current = self.nodes[rx_idx].buckets[install_layer][install_slot];
                            let cur_hops = self.nodes[rx_idx].hops_for_rep(current);
                            let cur_fwd_hops = current
                                .next_hop()
                                .and_then(|f| self.nodes[rx_idx].guru_knowledge.get(&f))
                                .map(|p| p.len() - 1)
                                .unwrap_or(0);

                            let improve = total_hops < cur_hops
                                || (total_hops == cur_hops && hops_to_fwd > cur_fwd_hops);

                            if improve {
                                self.nodes[rx_idx].buckets[install_layer][install_slot] =
                                    if self.nodes[rx_idx].guru_knowledge.contains_key(&rep)
                                        && !held_visited.contains(&rep)
                                    {
                                        Rep::Rep(rep)
                                    } else {
                                        Rep::Forwarder {
                                            rep,
                                            forwarder: best_fwd,
                                            hops: total_hops.min(u8::MAX as usize) as u8,
                                        }
                                    };
                            }
                            accepted_for_paused = true;
                        }
                    }
                }

                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }

                if accepted_for_paused {
                    self.nodes[rx_idx].pending_bucket_rreqs.remove(&(
                        target_layer,
                        target_prefix,
                        target_slot,
                    ));

                    let resumed: Vec<ReassembledBundlphin> =
                        self.nodes[rx_idx].paused_bundlphins.drain(..).collect();
                    for mut held_pkt in resumed {
                        self.forward_routed_bundlphin(rx_addr, &mut held_pkt);
                    }
                }
            }

            Payload::Join {
                joining_node,
                target_layer,
                ..
            } => {
                if rx_addr == joining_node {
                    return;
                }
                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }

                let shared = deepest_shared_layer(rx_addr, joining_node);

                if (shared >= target_layer || !self.nodes[rx_idx].is_anchored_at(0))
                    && rx_addr != joining_node
                {
                    self.complete_join_at_dead_end(rx_addr, from_addr, joining_node, shared, &pkt);
                } else {
                    self.forward_routed_bundlphin(rx_addr, &mut pkt);
                }
            }

            Payload::OverlayFlood {
                joining_node,
                layer,
                bucket_prefix: target_pref,
            } => {
                if !self.nodes[rx_idx].seen_floods.insert(pkt.header.id) {
                    return;
                }
                if bucket_prefix(rx_addr, layer) == target_pref {
                    let hops_taken = pkt
                        .route_taken
                        .as_ref()
                        .map(|r| (r.route_taken.len() - 1).min(u8::MAX as usize) as u8)
                        .unwrap_or(1);

                    if rx_addr == joining_node {
                        let anchor = pkt.header.origin;
                        let anchor_slot = layer_digit(anchor, layer);
                        if anchor != rx_addr {
                            self.nodes[rx_idx].buckets[layer][anchor_slot] =
                                if self.nodes[rx_idx].guru_knowledge.contains_key(&anchor) {
                                    Rep::Rep(anchor)
                                } else {
                                    Rep::Forwarder {
                                        rep: anchor,
                                        forwarder: from_addr,
                                        hops: hops_taken,
                                    }
                                };
                        }
                    } else {
                        let slot = layer_digit(joining_node, layer);
                        if matches!(self.nodes[rx_idx].buckets[layer][slot], Rep::Unanchored) {
                            self.nodes[rx_idx].buckets[layer][slot] = if self.nodes[rx_idx]
                                .guru_knowledge
                                .contains_key(&joining_node)
                            {
                                Rep::Rep(joining_node)
                            } else {
                                Rep::Forwarder {
                                    rep: joining_node,
                                    forwarder: from_addr,
                                    hops: hops_taken,
                                }
                            };
                        }
                    }
                    let links = self.nodes[rx_idx].physical_links.clone();
                    for nbr in links {
                        if nbr != from_addr && bucket_prefix(nbr, layer) == target_pref {
                            self.transmit_bundlphin(
                                rx_addr,
                                nbr,
                                pkt.header.clone(),
                                pkt.route_taken.clone(),
                                None,
                                None,
                                None,
                            );
                        }
                    }
                }
            }
        }
    }

    fn on_new_guru_peer(&mut self, node_addr: Address, peer: Address) {
        self.send_grafting_info(node_addr, peer);
        self.send_grafting_info(peer, node_addr);
    }

    fn send_grafting_info(&mut self, from: Address, to: Address) {
        let from_idx = self.addr_to_pos[&from];
        let Some(route) = self.nodes[from_idx].guru_knowledge.get(&to).cloned() else {
            return;
        };
        let Some(payload) = self.nodes[from_idx].compose_grafting_info(to) else {
            return;
        };
        if let Payload::GraftingInfo { ref entries, .. } = payload {
            if self.nodes[from_idx].last_sent_grafting.get(&to) == Some(entries) {
                return;
            }
            self.nodes[from_idx]
                .last_sent_grafting
                .insert(to, entries.clone());
        }
        let id = self.alloc_id();
        let rt_id = self.alloc_id();
        let sr_id = self.alloc_id();
        let mut pkt = ReassembledBundlphin {
            fyi: None,
            shortcut: None,

            header: BundlphinHeader {
                repaired_egress: false,
                id,
                origin: from,
                destination: Some(to),
                payload,
                requires_route_taken: true,
                requires_source_route: true,
                bounced_down_at: HashSet::new(),
            },
            route_taken: Some(RouteTakenSidecar {
                sidecar_id: rt_id,
                parent_bundlphin: id,
                route_taken: vec![from],
            }),
            source_route: Some(SourceRouteSidecar {
                sidecar_id: sr_id,
                parent_bundlphin: id,
                route,
            }),
        };
        self.stats.grafting_sent += 1;
        self.transmit_next_source_hop(from, &mut pkt);
    }

    /// Checks whether `curr` has a strictly shorter path in `Guru Knowledge` to any
    /// downstream hop in `active_route[pos + 2..]`. Returns the spliced shorter route if found.
    fn find_shorter_splice(&self, curr: Address, active_route: &[Address]) -> Option<Vec<Address>> {
        let curr_idx = self.addr_to_pos[&curr];
        let pos = active_route.iter().position(|&x| x == curr)?;
        if pos + 2 >= active_route.len() {
            return None; // Already 1 hop from the end of this SourceRoute segment
        }

        let mut best_spliced: Option<Vec<Address>> = None;
        let mut best_gain = 0usize;

        for target_idx in (pos + 2)..active_route.len() {
            let target = active_route[target_idx];
            let orig_hops = target_idx - pos;
            if let Some(guru_path) = self.nodes[curr_idx].guru_knowledge.get(&target) {
                let new_hops = guru_path.len() - 1;
                if new_hops < orig_hops {
                    let gain = orig_hops - new_hops;
                    if gain > best_gain {
                        let mut spliced = guru_path.clone();
                        spliced.extend_from_slice(&active_route[(target_idx + 1)..]);
                        best_gain = gain;
                        best_spliced = Some(spliced);
                    }
                }
            }
        }
        best_spliced
    }

    fn advance_source_route_if_in_flight(
        &mut self,
        curr: Address,
        pkt: &mut ReassembledBundlphin,
    ) -> bool {
        // Active route is `shortcut` if in Mode 2, otherwise `source_route` (Mode 1).
        let active_last = pkt
            .shortcut
            .as_ref()
            .and_then(|sc| sc.route.last().copied())
            .or_else(|| {
                pkt.source_route
                    .as_ref()
                    .and_then(|sr| sr.route.last().copied())
            });

        let Some(last_hop) = active_last else {
            return false;
        };

        if last_hop == curr {
            pkt.shortcut = None;
            pkt.source_route = None;
            return false;
        }

        // Check for a shorter Guru Knowledge bypass to any downstream node in the active route.
        let active_route = pkt
            .shortcut
            .as_ref()
            .map(|sc| sc.route.clone())
            .or_else(|| pkt.source_route.as_ref().map(|sr| sr.route.clone()))
            .unwrap();

        if let Some(spliced_route) = self.find_shorter_splice(curr, &active_route) {
            if let Some(ref mut sc) = pkt.shortcut {
                // Mode 2 (Already on ShortCut): redirect in-place without splitting!
                sc.route = spliced_route;
                self.stats.shortcuts_redirected += 1;
                self.transmit_next_source_hop(curr, pkt);
                return true;
            } else {
                // Mode 1 (Original SourceRoute): split ONCE—emit 1 braided ShortCut copy
                // AND continue forwarding the original SourceRoute copy as a fallback.
                let sc_id = self.alloc_id();
                let mut sc_pkt = pkt.clone();
                sc_pkt.shortcut = Some(ShortCutSidecar {
                    sidecar_id: sc_id,
                    parent_bundlphin: pkt.header.id,
                    route: spliced_route,
                });
                self.stats.shortcuts_created += 1;
                self.transmit_next_source_hop(curr, &mut sc_pkt);
                // Fall through to also advance the original `source_route` packet!
            }
        }

        self.transmit_next_source_hop(curr, pkt);
        true
    }

    fn transmit_next_source_hop(&mut self, curr: Address, pkt: &mut ReassembledBundlphin) {
        let active_route = pkt
            .shortcut
            .as_ref()
            .map(|sc| sc.route.clone())
            .or_else(|| pkt.source_route.as_ref().map(|sr| sr.route.clone()));

        let Some(route) = active_route else {
            return;
        };
        let Some(pos) = route.iter().position(|&x| x == curr) else {
            return;
        };
        if pos + 1 >= route.len() {
            return;
        }
        let next_hop = route[pos + 1];
        let curr_idx = self.addr_to_pos[&curr];

        // If a physical link broke mid-flight:
        // - If on a `ShortCut`, emit `RERR` back along `RouteTaken` to prune the stale path
        //   while the braided original `SourceRoute` copy still delivers the packet.
        if !self.nodes[curr_idx].physical_links.contains(&next_hop) {
            if pkt.shortcut.is_some() {
                self.emit_rerr(curr, next_hop, pkt);
                return;
            }
            if !matches!(pkt.header.payload, Payload::Data { .. }) {
                return;
            }
            // Egress Route Repair: buffer Data packet and poll intact 1-hop neighbors for `next_hop`.
            let already_polling = self.nodes[curr_idx]
                .pending_egress_repairs
                .contains_key(&next_hop);
            self.nodes[curr_idx]
                .pending_egress_repairs
                .entry(next_hop)
                .or_default()
                .push(pkt.clone());

            if !already_polling {
                self.stats.egress_repairs_initiated += 1;
                let links = self.nodes[curr_idx].physical_links.clone();
                for nbr in links {
                    let poll_id = self.alloc_id();
                    let header = BundlphinHeader {
                        id: poll_id,
                        origin: curr,
                        destination: Some(nbr),
                        payload: Payload::EgressRepairPoll {
                            requester: curr,
                            missing_next_hop: next_hop,
                        },
                        requires_route_taken: false,
                        requires_source_route: false,
                        bounced_down_at: HashSet::new(),
                        repaired_egress: false,
                    };
                    self.transmit_bundlphin(curr, nbr, header, None, None, None, None);
                }
            }
            return;
        }

        self.transmit_bundlphin(
            curr,
            next_hop,
            pkt.header.clone(),
            pkt.route_taken.clone(),
            pkt.source_route.clone(),
            pkt.fyi.clone(),
            pkt.shortcut.clone(),
        );
    }

    fn emit_rerr(&mut self, dead_from: Address, dead_to: Address, pkt: &ReassembledBundlphin) {
        let curr_idx = self.addr_to_pos[&dead_from];
        self.nodes[curr_idx].guru_knowledge.retain(|_, path| {
            !path.windows(2).any(|w| {
                (w[0] == dead_from && w[1] == dead_to) || (w[0] == dead_to && w[1] == dead_from)
            })
        });

        let Some(rt) = &pkt.route_taken else {
            return;
        };
        if rt.route_taken.len() < 2 {
            return;
        }
        let rev_route = self.build_reverse_route(&rt.route_taken);

        let rerr_id = self.alloc_id();
        let rt_id = self.alloc_id();
        let sr_id = self.alloc_id();
        let mut rerr_pkt = ReassembledBundlphin {
            header: BundlphinHeader {
                repaired_egress: false,
                id: rerr_id,
                origin: dead_from,
                destination: rev_route.last().copied(),
                payload: Payload::Rerr { dead_from, dead_to },
                requires_route_taken: true,
                requires_source_route: true,
                bounced_down_at: HashSet::new(),
            },
            route_taken: Some(RouteTakenSidecar {
                sidecar_id: rt_id,
                parent_bundlphin: rerr_id,
                route_taken: vec![dead_from],
            }),
            source_route: Some(SourceRouteSidecar {
                sidecar_id: sr_id,
                parent_bundlphin: rerr_id,
                route: rev_route,
            }),
            fyi: None,
            shortcut: None,
        };
        self.stats.rerrs_sent += 1;
        self.transmit_next_source_hop(dead_from, &mut rerr_pkt);
    }

    pub fn emit_join_to(&mut self, joining_addr: Address, anchor_rep: Address) {
        let join_id = self.alloc_id();
        let rt_id = self.alloc_id();
        let target_layer = deepest_shared_layer(joining_addr, anchor_rep).min(L_MAX - 1);
        let target_slot = layer_digit(joining_addr, target_layer);
        let mut pkt = ReassembledBundlphin {
            shortcut: None,
            fyi: None,
            header: BundlphinHeader {
                repaired_egress: false,
                id: join_id,
                origin: joining_addr,
                destination: Some(anchor_rep),
                payload: Payload::Join {
                    joining_node: joining_addr,
                    target_layer,
                    target_slot,
                },
                requires_route_taken: true,
                requires_source_route: true,
                bounced_down_at: HashSet::new(),
            },
            route_taken: Some(RouteTakenSidecar {
                sidecar_id: rt_id,
                parent_bundlphin: join_id,
                route_taken: vec![joining_addr],
            }),
            source_route: None,
        };
        self.stats.joins_sent += 1;
        self.forward_routed_bundlphin(joining_addr, &mut pkt);
    }

    pub fn drain_wire(&mut self, max_events: usize) -> usize {
        let mut processed = 0;
        while let Some(tx) = self.wire_queue.pop_front() {
            processed += 1;
            assert!(
                processed <= max_events,
                "Wire event limit ({}) exceeded; possible routing or flood loop",
                max_events
            );
            self.handle_transmission(tx);
        }

        for node in &mut self.nodes {
            if !node.pending_bucket_rreqs.is_empty() {
                node.pending_bucket_rreqs.clear();
                node.paused_bundlphins.clear();
            }
        }
        processed
    }

    fn complete_join_at_dead_end(
        &mut self,
        dead_end: Address,
        prev_hop: Address,
        joining_node: Address,
        shared_layer: usize,
        pkt: &ReassembledBundlphin,
    ) {
        let idx = self.addr_to_pos[&dead_end];
        let slot = layer_digit(joining_node, shared_layer);
        let hops_taken = pkt
            .route_taken
            .as_ref()
            .map(|r| r.route_taken.len() - 1)
            .unwrap_or(1);

        self.nodes[idx].buckets[shared_layer][slot] =
            if self.nodes[idx].guru_knowledge.contains_key(&joining_node) {
                Rep::Rep(joining_node)
            } else {
                Rep::Forwarder {
                    rep: joining_node,
                    forwarder: prev_hop,
                    hops: hops_taken.min(u8::MAX as usize) as u8,
                }
            };

        self.broadcast_overlay_flood(dead_end, joining_node, shared_layer);
    }

    fn forward_routed_bundlphin(&mut self, curr: Address, pkt: &mut ReassembledBundlphin) {
        let curr_idx = self.addr_to_pos[&curr];

        if let Some(dst) = pkt.header.destination {
            if let Some(direct) = self.nodes[curr_idx].guru_knowledge.get(&dst).cloned() {
                self.attach_and_send_source_route(curr, pkt, direct);
                return;
            }
        }

        let target_addr = match &pkt.header.payload {
            Payload::Join { joining_node, .. } => *joining_node,
            _ => pkt.header.destination.unwrap(),
        };
        let max_layer = (deepest_shared_layer(curr, target_addr) + 1).min(L_MAX);

        let already_visited: HashSet<Address> = pkt
            .route_taken
            .as_ref()
            .map(|rt| rt.route_taken.iter().copied().collect())
            .unwrap_or_default();

        for layer in (0..=max_layer).rev() {
            if pkt.header.bounced_down_at.contains(&(curr, layer)) {
                continue;
            }
            let slot = layer_digit(target_addr, layer);
            if let Some(next_hop) = self.nodes[curr_idx].buckets[layer][slot].next_hop() {
                if next_hop != curr {
                    if let Some(route) = self.nodes[curr_idx].guru_knowledge.get(&next_hop).cloned()
                    {
                        let creates_loop =
                            route[1..].iter().any(|hop| already_visited.contains(hop));
                        if creates_loop {
                            self.nodes[curr_idx].buckets[layer][slot] = Rep::Unanchored;
                        } else {
                            self.attach_and_send_source_route(curr, pkt, route);
                            return;
                        }
                    }
                }
            }
            pkt.header.bounced_down_at.insert((curr, layer));
        }

        pkt.header.bounced_down_at.retain(|&(n, _)| n != curr);
        self.nodes[curr_idx].paused_bundlphins.push(pkt.clone());
        let shared = deepest_shared_layer(curr, target_addr);
        let req_layer = if curr == target_addr {
            0
        } else {
            (shared + 1).min(L_MAX - 1)
        };
        let req_prefix = bucket_prefix(target_addr, req_layer);
        let req_slot = layer_digit(target_addr, req_layer);
        let key = (req_layer, req_prefix, req_slot);

        if self.nodes[curr_idx].pending_bucket_rreqs.insert(key) {
            let rreq_id = self.alloc_id();
            let rt_id = self.alloc_id();
            self.nodes[curr_idx].seen_floods.insert(rreq_id);
            let links = self.nodes[curr_idx].physical_links.clone();
            for nbr in links {
                self.stats.rreqs_sent += 1;
                let header = BundlphinHeader {
                    repaired_egress: false,
                    id: rreq_id,
                    origin: curr,
                    destination: None,
                    payload: Payload::BucketRreq {
                        origin: curr,
                        target_layer: req_layer,
                        target_prefix: req_prefix,
                        target_slot: req_slot,
                    },
                    requires_route_taken: true,
                    requires_source_route: false,
                    bounced_down_at: HashSet::new(),
                };
                let rt = RouteTakenSidecar {
                    sidecar_id: rt_id,
                    parent_bundlphin: rreq_id,
                    route_taken: vec![curr],
                };
                self.transmit_bundlphin(curr, nbr, header, Some(rt), None, None, None);
            }
        }
    }

    fn attach_and_send_source_route(
        &mut self,
        curr: Address,
        pkt: &mut ReassembledBundlphin,
        route: Vec<Address>,
    ) {
        let sidecar_id = self.alloc_id();
        let curr_idx = self.addr_to_pos[&curr];
        assert!(
            self.nodes[curr_idx]
                .seen_sidecars
                .insert((pkt.header.id, sidecar_id)),
            "Duplicate (parent={}, sidecar={}) at {}",
            pkt.header.id,
            sidecar_id,
            curr
        );
        pkt.source_route = Some(SourceRouteSidecar {
            sidecar_id,
            parent_bundlphin: pkt.header.id,
            route,
        });
        self.transmit_next_source_hop(curr, pkt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    #[test]
    fn test_friendlies_fyi_grreq_tightens_forwarder_62_to_59() {
        let mut net = LinearNetwork::new_1k_line();
        net.run_actual_bootstrap();

        let idx0 = net.addr_to_pos[&0];
        // Start Node 0 with its suboptimal 1-hop neighbor `62` so Friendlies (FYI + GRREQ)
        // demonstrates tightening from `62` to a multi-hop Guru stride (`59..=61`).
        net.nodes[idx0].buckets[0][0] = Rep::Forwarder {
            rep: 15,
            forwarder: 62,
            hops: 48,
        };

        net.send_data(0, 1, "trigger friendlies");

        assert!(
            net.stats.fyi_sent > 0,
            "Expected intermediate node to attach FYI sidecar"
        );
        assert!(
            net.stats.grreqs_sent > 0,
            "Expected destination 1 to emit GRREQ to 0 | {}",
            net.debug_state(0, 1)
        );

        let Rep::Forwarder { rep, forwarder, .. } = net.nodes[idx0].buckets[0][0] else {
            panic!("Expected Rep::Forwarder at node 0 L0 slot 0")
        };
        assert_eq!(rep, 1);
        assert!(
            (59..=61).contains(&forwarder),
            "Expected forwarder to tighten from 62 into multi-hop Guru horizon 59..=61, got {}",
            forwarder
        );
    }

    #[test]
    fn test_actual_packet_driven_bootstrap_and_route_0_to_1() {
        let mut net = LinearNetwork::new_1k_line();
        let total_wire_events = net.run_actual_bootstrap();

        assert!(total_wire_events > 0);
        assert!(net.stats.beacons_sent >= (MAX_ADDR + 1) as usize);
        assert!(net.stats.creqs_sent > 0);
        assert!(net.stats.grafting_sent > 0);
        assert!(net.stats.sidecars_sent > 0);
        assert_eq!(net.stats.parents_held_for_sidecar, 0);

        for node in &net.nodes {
            assert!(
                node.guru_knowledge.len() <= MAX_GURU_NEIGHBORS,
                "Node {} exceeded Guru Knowledge cap: {}",
                node.addr,
                node.guru_knowledge.len()
            );
        }
        let idx0 = net.addr_to_pos[&0];
        let known_by_0: BTreeSet<Address> =
            net.nodes[idx0].guru_knowledge.keys().copied().collect();
        assert_eq!(known_by_0, (59..=62).collect());

        assert_eq!(
            net.nodes[idx0].buckets[0][0],
            Rep::Forwarder {
                rep: 15,
                forwarder: 59,
                hops: 48,
            }
        );

        let idx1 = net.addr_to_pos[&1];
        assert_eq!(
            net.nodes[idx1].buckets[0][0].representative(),
            Some(0),
            "{}",
            net.debug_state(0, 1)
        );
        net.send_data(0, 1, "hello from 0 to 1");
        assert_eq!(net.nodes[idx1].inbox.len(), 1);
        let delivered = &net.nodes[idx1].inbox[0];
        let taken = &delivered.route_taken.as_ref().unwrap().route_taken;
        assert_eq!(*taken.first().unwrap(), 0);
        assert_eq!(*taken.last().unwrap(), 1);
        assert_eq!(taken.len(), 63);
    }

    #[test]
    fn test_cold_start_bucket_rreq_chain_crystallization() {
        let mut net = LinearNetwork::new_1k_line();

        net.boot_node(0);
        net.drain_wire(10_000);

        net.emit_join_from_0();
        net.drain_wire(50_000);

        assert!(net.stats.rreqs_sent > 0);
        assert!(net.stats.rreps_sent > 0);

        let idx0 = net.addr_to_pos[&0];
        assert_eq!(
            net.nodes[idx0].buckets[0][0],
            Rep::Forwarder {
                rep: 15,
                forwarder: 59,
                hops: 48,
            }
        );
    }

    #[test]
    fn test_mandatory_sidecar_hold_before_rebroadcast() {
        let mut net = LinearNetwork::new_1k_line();
        let creq_id = 9999;
        let rt_id = 10000;

        net.wire_queue.push_back(Transmission {
            from: 0,
            to: 62,
            frame: WireFrame::ParentBundlphin(BundlphinHeader {
                repaired_egress: false,
                id: creq_id,
                origin: 0,
                destination: Some(60),
                payload: Payload::Creq {
                    origin: 0,
                    target: 60,
                    max_hops: 2,
                },
                requires_route_taken: true,
                requires_source_route: false,
                bounced_down_at: HashSet::new(),
            }),
        });
        net.drain_wire(10);

        let idx62 = net.addr_to_pos[&62];
        assert_eq!(net.stats.parents_held_for_sidecar, 1);
        assert!(net.nodes[idx62].held_parents.contains_key(&creq_id));
        assert_eq!(net.stats.creqs_sent, 0);

        net.wire_queue.push_back(Transmission {
            from: 0,
            to: 62,
            frame: WireFrame::Sidecar(SidecarPacket {
                sidecar_id: rt_id,
                parent_bundlphin: creq_id,
                payload: SidecarPayload::RouteTaken(RouteTakenSidecar {
                    sidecar_id: rt_id,
                    parent_bundlphin: creq_id,
                    route_taken: vec![0],
                }),
            }),
        });
        net.drain_wire(2_000);

        assert!(!net.nodes[idx62].held_parents.contains_key(&creq_id));
        assert!(net.stats.creqs_sent > 0);
    }

    #[test]
    fn test_shuffled_random_addresses_non_topological_convergence() {
        let mut net = LinearNetwork::new_shuffled_line(0xDEAD_BEEF_1234_5678);

        for addr in 0..=MAX_ADDR {
            net.boot_node(addr);
        }
        net.drain_wire(300_000);

        for addr in 0..=MAX_ADDR {
            net.emit_join_for(addr);
            net.drain_wire(250_000);
        }

        let left_end = net.nodes.first().unwrap().addr;
        let right_end = net.nodes.last().unwrap().addr;
        let right_idx = net.addr_to_pos[&right_end];

        net.send_data(left_end, right_end, "non-topological end-to-end");
        assert_eq!(
            net.nodes[right_idx].inbox.len(),
            1,
            "Expected packet from {} to {} to succeed | {}",
            left_end,
            right_end,
            net.debug_state(left_end, right_end)
        );
        let taken = &net.nodes[right_idx].inbox[0]
            .route_taken
            .as_ref()
            .unwrap()
            .route_taken;
        assert_eq!(*taken.first().unwrap(), left_end);
        assert_eq!(*taken.last().unwrap(), right_end);
    }

    #[test]
    fn test_mobility_link_swap_and_reconvergence() {
        let mut net = LinearNetwork::new_1k_line();
        net.run_actual_bootstrap();

        let idx1 = net.addr_to_pos[&1];
        net.send_data(0, 1, "before move");
        assert_eq!(
            net.nodes[idx1].inbox.len(),
            1,
            "Baseline delivery 0 -> 1 failed | {}",
            net.debug_state(0, 1)
        );
        let heal_events = net.relocate_node_on_line(30, 5, 4);
        assert!(heal_events > 0);

        net.send_data(0, 1, "after move to 1");
        assert_eq!(net.nodes[idx1].inbox.len(), 2);

        let idx30 = net.addr_to_pos[&30];
        net.send_data(0, 30, "after move to 30");
        assert_eq!(net.nodes[idx30].inbox.len(), 1);
    }
    #[test]
    fn test_braided_shortcut_two_mode_no_storm_and_faster_delivery() {
        let mut net = LinearNetwork::new_1k_line();
        net.run_actual_bootstrap();

        // Add a direct 1-hop physical shortcut bridge between 62 and 59 (bypassing 61, 60)
        // AND a second shortcut bridge between 59 and 55 (bypassing 58, 57, 56).
        let idx62 = net.addr_to_pos[&62];
        let idx59 = net.addr_to_pos[&59];
        let idx55 = net.addr_to_pos[&55];

        net.nodes[idx62].physical_links.push(59);
        net.nodes[idx59].physical_links.push(62);
        net.nodes[idx62].guru_knowledge.insert(59, vec![62, 59]);

        net.nodes[idx59].physical_links.push(55);
        net.nodes[idx55].physical_links.push(59);
        net.nodes[idx59].guru_knowledge.insert(55, vec![59, 55]);

        // Segment 1 (0 -> 59) splits once at 62 (Mode 1), and Segment 2 (59 -> 55) splits once at 59 (Mode 1),
        // while any multi-hop ShortCut redirects in-place (Mode 2) without exponential packet storms.
        let idx1 = net.addr_to_pos[&1];
        net.send_data(0, 1, "braided shortcut test");

        assert_eq!(
            net.stats.shortcuts_created, 2,
            "Mode 1 must split once per shortcutted segment (at 62 and 59), never exponentially"
        );
        assert_eq!(
            net.nodes[idx1].inbox.len(),
            1,
            "Destination 1 must deliver exactly 1 copy after deduplicating braided arrivals"
        );
        assert!(
            net.stats.duplicate_deliveries_dropped <= 2,
            "Destination 1 must never deliver duplicate braided copies"
        );

        // First arrival at Node 1 took the shorter braided path (< 63 nodes)!
        let taken = &net.nodes[idx1].inbox[0]
            .route_taken
            .as_ref()
            .unwrap()
            .route_taken;
        assert!(
            taken.len() < 63,
            "Expected braided ShortCut path (< 63 nodes), got {}",
            taken.len()
        );
    }
    #[test]
    fn test_shortcut_link_break_emits_rerr_while_original_delivers() {
        let mut net = LinearNetwork::new_1k_line();
        net.run_actual_bootstrap();

        // Install a shortcut path `[62, 59]` at Node 62, then sever the physical link `62 -/- 59`
        // without notifying 62 yet so the ShortCut copy hits a broken link mid-flight.
        let idx62 = net.addr_to_pos[&62];
        net.nodes[idx62].guru_knowledge.insert(59, vec![62, 59]);

        let idx1 = net.addr_to_pos[&1];
        net.send_data(0, 1, "shortcut break with original fallback");

        assert_eq!(
            net.stats.shortcuts_created, 1,
            "Expected 62 to attempt braided ShortCut"
        );
        assert!(
            net.stats.rerrs_sent > 0,
            "Expected broken ShortCut link to emit RERR"
        );
        assert_ne!(
            net.nodes[idx62].guru_knowledge.get(&59),
            Some(&vec![62, 59]),
            "Expected RERR to prune broken 1-hop `[62, 59]` shortcut from Node 62's Guru Knowledge"
        );
        // Meanwhile, the braided original SourceRoute `[0, 62, 61, 60, 59]` still delivered!
        assert_eq!(net.nodes[idx1].inbox.len(), 1);
    }
    #[test]
    fn test_two_phase_link_failure_healing_type1_type2a_type2b() {
        let mut net = LinearNetwork::new_1k_line();
        net.run_actual_bootstrap();

        // Add a parallel detour link `15 <-> 12` (bypassing `14` and `13`),
        // then sever the primary physical link `14 -/- 13`.
        let idx15 = net.addr_to_pos[&15];
        let idx12 = net.addr_to_pos[&12];
        net.nodes[idx15].physical_links.push(12);
        net.nodes[idx12].physical_links.push(15);
        net.nodes[idx15].guru_knowledge.insert(12, vec![15, 12]);
        net.nodes[idx12].guru_knowledge.insert(15, vec![12, 15]);

        let heal_events = net.break_link_and_heal(14, 13);
        assert!(heal_events > 0);
        assert!(
            net.stats.type1_heals_sent > 0,
            "Expected Phase 1 (Type I) upward invalidation"
        );
        assert!(
            net.stats.type2a_heals_sent > 0,
            "Expected Phase 2a (Type IIa) Search Mode"
        );
        assert!(
            net.stats.type2b_heals_sent > 0,
            "Expected Phase 2b (Type IIb) Resolution Mode"
        );

        // Verify Data from 0 to 1 routes cleanly across the healed `15 -> 12` detour
        // without touching the broken `14 -/- 13` link!
        let idx1 = net.addr_to_pos[&1];
        net.send_data(0, 1, "post-heal packet");
        assert_eq!(net.nodes[idx1].inbox.len(), 1);
        let taken = &net.nodes[idx1].inbox[0]
            .route_taken
            .as_ref()
            .unwrap()
            .route_taken;
        assert!(
            !taken
                .windows(2)
                .any(|w| (w[0] == 14 && w[1] == 13) || (w[0] == 13 && w[1] == 14)),
            "Packet traversed severed link 14-13: {:?}",
            taken
        );
    }
    #[test]
    fn test_egress_route_repair_missed_ack_local_detour() {
        let mut net = LinearNetwork::new_1k_line();
        net.run_actual_bootstrap();

        // Give Node 3 a detour link to 1, then sever the final egress link `2 -/- 1`.
        // Node 2 still thinks `1` is 1 hop away (`[2, 1]`), so it triggers Egress Route Repair
        // by polling neighbor `3`, splicing `[2, 3, 1]`, and receiving `EgressPathUpdate` from `1`.
        let idx3 = net.addr_to_pos[&3];
        let idx2 = net.addr_to_pos[&2];
        let idx1 = net.addr_to_pos[&1];

        net.nodes[idx3].physical_links.push(1);
        net.nodes[idx1].physical_links.push(3);
        net.nodes[idx2].physical_links.retain(|&x| x != 1);
        net.nodes[idx1].physical_links.retain(|&x| x != 2);

        net.send_data(0, 1, "egress repair packet");

        assert_eq!(
            net.stats.egress_repairs_initiated,
            1,
            "{}",
            net.debug_state(2, 1)
        );
        assert_eq!(net.stats.egress_repairs_succeeded, 1);
        assert!(net.stats.egress_path_updates_sent > 0);
        assert_eq!(net.nodes[idx1].inbox.len(), 1);
        assert_eq!(
            net.nodes[idx2].guru_knowledge.get(&1),
            Some(&vec![2, 3, 1]),
            "Expected destination 1's path update to repair Node 2's Guru Knowledge"
        );
    }

    #[test]
    fn test_unidirectional_asymmetric_link_cycle_convergence() {
        let mut net = LinearNetwork::new_1k_line();

        // Make the `0 <-> 62` link strictly unidirectional (`0 -> 62` only; `62` cannot reach `0` directly),
        // and add a 2-hop return cycle `62 -> 61 -> 0` so `62` must discover its `IN-neighbor` `0`
        // via asymmetric CREQ cycle traversal (`62 -> 61 -> 0 -> 62`).
        let idx62 = net.addr_to_pos[&62];
        let idx61 = net.addr_to_pos[&61];
        net.nodes[idx62].physical_links.retain(|&x| x != 0);
        net.nodes[idx61].physical_links.push(0);

        net.run_actual_bootstrap();

        // Verify `62` learned the asymmetric 2-hop return path `[62, 61, 0]` to `IN-neighbor` `0`,
        // never an invalid direct `[62, 0]` link!
        assert_eq!(
            net.nodes[idx62].guru_knowledge.get(&0),
            Some(&vec![62, 61, 0]),
            "Expected 62 to cache asymmetric return cycle `[62, 61, 0]` for IN-neighbor 0"
        );

        // Verify end-to-end Data (`0 -> 1`) and reverse `GRREQ` (`1 -> 0`) both succeed across
        // the asymmetric link!
        let idx1 = net.addr_to_pos[&1];
        net.send_data(0, 1, "asymmetric link data");
        assert_eq!(net.nodes[idx1].inbox.len(), 1);
        assert!(net.stats.grreqs_sent > 0);
    }
}
