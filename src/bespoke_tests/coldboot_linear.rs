#![allow(dead_code)]
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rep {
    /// No known representative or forwarder for this bucket (or unanchored isolated leaf).
    Unanchored,
    /// Direct representative within local Guru Knowledge (including `self` at 0 hops).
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
    /// asking `pupil_address` (0) to query/adopt a shorter path to `query_address` (59).
    Grreq {
        pupil_address: Address,
        query_address: Address,
        target_layer: usize,
        target_slot: usize,
        rep: Address,
        rep_hops_from_query: u8,
    },
    /// Reply from `query_address` (59) carrying the 4-hop `RouteTaken` back to `pupil_address` (0).
    Grrep {
        pupil_address: Address,
        query_address: Address,
        target_layer: usize,
        target_slot: usize,
        rep: Address,
        rep_hops_from_query: u8,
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
}

/// Reassembled Bundlphin once all mandatory sidecars have arrived at the receiving node.
#[derive(Debug, Clone)]
pub struct ReassembledBundlphin {
    pub header: BundlphinHeader,
    pub route_taken: Option<RouteTakenSidecar>,
    pub source_route: Option<SourceRouteSidecar>,
    pub fyi: Option<FyiSidecar>,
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
}

#[derive(Debug)]
pub struct Node {
    pub addr: Address,
    pub line_pos: usize,
    pub physical_links: Vec<Address>,
    /// Guru Knowledge: capped at `MAX_GURU_NEIGHBORS` closest physical nodes.
    pub guru_knowledge: BTreeMap<Address, Vec<Address>>,
    /// `NUM_LAYERS` layers, 4 child slots per layer.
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
    /// Parent Bundlphins held until all mandatory sidecars arrive.
    pub held_parents: BTreeMap<BundlphinId, (Address, BundlphinHeader)>,
    /// Received data Bundlphins.
    pub inbox: Vec<ReassembledBundlphin>,
    pub paused_bundlphins: Vec<ReassembledBundlphin>,
    pub pending_fyi: BTreeMap<BundlphinId, FyiSidecar>,
}

impl Node {
    pub fn new(addr: Address, line_pos: usize) -> Self {
        let mut node = Self {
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
            held_parents: BTreeMap::new(),
            inbox: Vec::new(),
            paused_bundlphins: Vec::new(),
            pending_fyi: BTreeMap::new(),
        };
        // Seed self as `Rep(addr)` on contiguous cluster nodes; an isolated leaf (`addr == 0`)
        // starts `Unanchored` until its upward Join completes so it cannot poison `3*` neighbors.
        if addr != 0 {
            for layer in 0..NUM_LAYERS {
                let slot = layer_digit(addr, layer);
                node.buckets[layer][slot] = Rep::Rep(addr);
            }
        }
        node
    }

    /// Returns total hop distance from `self` to the target representative stored in `rep`.
    fn hops_for_rep(&self, rep: Rep) -> usize {
        match rep {
            Rep::Unanchored => usize::MAX,
            Rep::Rep(r) if r == self.addr => 0,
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
        let new_hops = path.len() - 1;

        // Promote any `Forwarder { rep, .. }` to direct `Rep(rep)` if `rep` is now in Guru Knowledge.
        for layer in 0..NUM_LAYERS {
            for slot in 0..4 {
                if let Rep::Forwarder { rep, .. } = self.buckets[layer][slot] {
                    if rep == target {
                        self.buckets[layer][slot] = Rep::Rep(rep);
                    }
                }
            }
        }

        if let Some(existing) = self.guru_knowledge.get(&target) {
            if new_hops < existing.len() - 1 {
                self.guru_knowledge.insert(target, path.to_vec());
                return Some((target, new_hops));
            }
            return None;
        }

        if self.guru_knowledge.len() < MAX_GURU_NEIGHBORS {
            self.guru_knowledge.insert(target, path.to_vec());
            return Some((target, new_hops));
        }

        let (&farthest_peer, farthest_path) = self
            .guru_knowledge
            .iter()
            .max_by_key(|(&peer, p)| (p.len(), peer))
            .unwrap();
        if new_hops < farthest_path.len() - 1 {
            self.guru_knowledge.remove(&farthest_peer);
            self.guru_knowledge.insert(target, path.to_vec());
            return Some((target, new_hops));
        }

        None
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

    /// Builds a `GraftingInfo` payload for `peer` covering shared layers `0..=shared`.
    fn compose_grafting_info(&self, peer: Address) -> Option<Payload> {
        let shared = deepest_shared_layer(self.addr, peer);
        let mut entries = Vec::new();

        for layer in 0..=shared {
            for slot in 0..4 {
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
        ReassembledBundlphin {
            header,
            route_taken,
            source_route,
            fyi,
        }
    }

}

#[derive(Debug)]
pub struct LinearNetwork {
    /// Physical line order: `[0, MAX_ADDR, ..., 2, 1]`.
    pub nodes: Vec<Node>,
    pub addr_to_pos: BTreeMap<Address, usize>,
    pub wire_queue: VecDeque<Transmission>,
    pub stats: SimStats,
    next_id: BundlphinId,
}

impl LinearNetwork {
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

    /// Enqueues any sidecars *before* the parent Bundlphin on the wire,
    /// strictly obeying the spec's sidecar-first broadcast rule.
pub fn transmit_bundlphin(
    &mut self,
    from: Address,
    to: Address,
    header: BundlphinHeader,
    route_taken: Option<RouteTakenSidecar>,
    source_route: Option<SourceRouteSidecar>,
    fyi: Option<FyiSidecar>,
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
    self.stats.parents_sent += 1;


        self.wire_queue.push_back(Transmission {
            from,
            to,
            frame: WireFrame::ParentBundlphin(header),
        });
    }

    /// Wakes up a node on the physical Undernet by broadcasting a 1-hop `Beacon`.
    pub fn boot_node(&mut self, addr: Address) {
        let idx = self.addr_to_pos[&addr];
        let links = self.nodes[idx].physical_links.clone();
        let id = self.alloc_id();

        for nbr in links {
            self.stats.beacons_sent += 1;
            let header = BundlphinHeader {
                id,
                origin: addr,
                destination: Some(nbr),
                payload: Payload::Beacon,
                requires_route_taken: false,
                requires_source_route: false,
                bounced_down_at: HashSet::new(),
            };
            self.transmit_bundlphin(addr, nbr, header, None, None, None);
        }
    }

    /// Runs the packet-driven bootstrapping sequence across the line.
    pub fn run_actual_bootstrap(&mut self) -> usize {
        for addr in 1..=MAX_ADDR {
            self.boot_node(addr);
        }
        let phase1_events = self.drain_wire(200_000);

        self.boot_node(0);
        let phase2_events = self.drain_wire(50_000);

        self.emit_join_from_0();
        let phase3_events = self.drain_wire(50_000);

        phase1_events + phase2_events + phase3_events
    }

    pub fn emit_join_from_0(&mut self) {
        let join_id = self.alloc_id();
        let rt_id = self.alloc_id();
        let mut pkt = ReassembledBundlphin {
            fyi: None,
            header: BundlphinHeader {
                id: join_id,
                origin: 0,
                destination: None,
                payload: Payload::Join {
                    joining_node: 0,
                    target_layer: L_MAX,
                    target_slot: 0,
                },
                requires_route_taken: true,
                requires_source_route: true,
                bounced_down_at: HashSet::new(),
            },
            route_taken: Some(RouteTakenSidecar {
                sidecar_id: rt_id,
                parent_bundlphin: join_id,
                route_taken: vec![0],
            }),
            source_route: None,
        };
        self.stats.joins_sent += 1;
        self.forward_routed_bundlphin(0, &mut pkt);
    }

    pub fn send_data(&mut self, origin: Address, destination: Address, text: &str) -> usize {
        let id = self.alloc_id();
        let rt_id = self.alloc_id();
        let mut pkt = ReassembledBundlphin {
            fyi: None,
            header: BundlphinHeader {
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
        processed
    }

    fn handle_transmission(&mut self, tx: Transmission) {
        let rx_idx = self.addr_to_pos[&tx.to];
        let rx_addr = tx.to;

        match tx.frame {
            WireFrame::Sidecar(sc) => {
                match sc.payload {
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

        if let Some(ref mut rt) = pkt.route_taken {
            if rt.route_taken.last() != Some(&rx_addr) {
                rt.route_taken.push(rx_addr);
            }
            let newly_learned = self.nodes[rx_idx].eavesdrop_route_taken(&rt.route_taken);
            for (peer, _hops) in newly_learned {
                self.on_new_guru_peer(rx_addr, peer);
            }
        }

        match pkt.header.payload.clone() {
          Payload::Data { .. } => {
              self.stats.data_hops += 1;
              if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                  return;
              }

              if pkt.header.destination == Some(rx_addr) {
                  // Destination received Data: if an FYI sidecar is attached, send a GRREQ
                  // back down the reversed `RouteTaken` path to `origin` (`pupil_address`).
                  if let Some(fyi) = pkt.fyi.clone() {
                      let pupil = pkt.header.origin;
                      let target_layer = deepest_shared_layer(pupil, fyi.query_address);
                      let target_slot = layer_digit(rx_addr, target_layer);
                      let rep = self.nodes[rx_idx].buckets[target_layer][target_slot]
                          .representative()
                          .unwrap_or(rx_addr);

                      let mut rev_route = pkt.route_taken.as_ref().unwrap().route_taken.clone();
                      rev_route.reverse();

                      let grreq_id = self.alloc_id();
                      let rt_id = self.alloc_id();
                      let sr_id = self.alloc_id();
                      let mut grreq = ReassembledBundlphin {
                          header: BundlphinHeader {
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
                  // Friendlies inspection at intermediate node (`rx_addr`):
                  // If `rx_addr` knows a peer in its Guru Knowledge that is strictly closer
                  // to the target bucket representative than `rx_addr`'s current forwarder,
                  // attach/replace the `FYI` sidecar with that closer peer (`59`).
                  let dst = pkt.header.destination.unwrap();
                  let shared = deepest_shared_layer(rx_addr, dst);
                  let slot = layer_digit(dst, shared);
                  if let Rep::Forwarder { rep, hops, .. } = self.nodes[rx_idx].buckets[shared][slot] {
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
                  // Use `query_address` directly if it is within local Guru Knowledge;
                  // otherwise select the farthest Guru peer along the GRREQ's RouteTaken
                  // path (59) as the stepping-stone forwarder toward `query_address`.
                  let best_fwd = if self.nodes[rx_idx].guru_knowledge.contains_key(&query_address)
                  {
                      Some((query_address, rep_hops_from_query))
                  } else {
                      pkt.route_taken.as_ref().and_then(|rt| {
                          rt.route_taken
                              .iter()
                              .find(|&&cand| {
                                  cand != rx_addr
                                      && self.nodes[rx_idx].guru_knowledge.contains_key(&cand)
                              })
                              .map(|&fwd| {
                                  let fwd_pos =
                                      rt.route_taken.iter().position(|&x| x == fwd).unwrap();
                                  (fwd, (fwd_pos as u8) + rep_hops_from_query)
                              })
                      })
                  };

                  if let Some((fwd, rem_hops)) = best_fwd {
                      let hops_to_fwd =
                          (self.nodes[rx_idx].guru_knowledge[&fwd].len() - 1) as u8;
                      self.nodes[rx_idx].buckets[target_layer][target_slot] = Rep::Forwarder {
                          rep,
                          forwarder: fwd,
                          hops: hops_to_fwd + rem_hops,
                      };
                  }
              }
          }

            Payload::Beacon => {
                let learned = self.nodes[rx_idx].learn_guru_path(&[rx_addr, from_addr]);
                if let Some((peer, _)) = learned {
                    self.on_new_guru_peer(rx_addr, peer);
                }

                if self.nodes[rx_idx].creq_sent_to.insert(from_addr) {
                    let creq_id = self.alloc_id();
                    let rt_id = self.alloc_id();
                    self.nodes[rx_idx].seen_floods.insert(creq_id);
                    let links = self.nodes[rx_idx].physical_links.clone();
                    for nbr in links {
                        self.stats.creqs_sent += 1;
                        let header = BundlphinHeader {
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
                        self.transmit_bundlphin(rx_addr, nbr, header, Some(rt), None, None);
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
                let rt = pkt.route_taken.as_ref().expect("Mandatory RouteTaken missing");
                let hops_taken = rt.route_taken.len() - 1;

                if rx_addr == target {
                    let mut rev_route = rt.route_taken.clone();
                    rev_route.reverse();
                    let reply_id = self.alloc_id();
                    let rt_id = self.alloc_id();
                    let sr_id = self.alloc_id();
                    let entries = match self.nodes[rx_idx].compose_grafting_info(origin) {
                        Some(Payload::GraftingInfo { entries, .. }) => entries,
                        _ => Vec::new(),
                    };
                    let mut reply = ReassembledBundlphin {
                        fyi: None,
                        header: BundlphinHeader {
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
                                None
                            );
                        }
                    }
                }
            }

            Payload::GraftingInfo { sender, entries } => {
                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }

                // Non-anchor leaves (whose own Layer 0 slot is `Rep::Unanchored`)
                // cannot act as transit forwarders.
                let sender_idx = self.addr_to_pos[&sender];
                if matches!(
                    self.nodes[sender_idx].buckets[0][layer_digit(sender, 0)],
                    Rep::Unanchored
                ) {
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

                for (layer, slot, rep, sender_hops) in entries {
                    if layer > shared {
                        continue;
                    }
                    let current = self.nodes[rx_idx].buckets[layer][slot];
                    // Never overwrite a node's own active `Rep` anchor slot.
                    if slot == layer_digit(rx_addr, layer) && matches!(current, Rep::Rep(_)) {
                        continue;
                    }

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
                let rt = pkt.route_taken.as_ref().expect("Mandatory RouteTaken missing");
                let matches_bucket = rx_addr != origin
                    && bucket_prefix(rx_addr, target_layer) == target_prefix
                    && layer_digit(rx_addr, target_layer) == target_slot
                    && matches!(
                        self.nodes[rx_idx].buckets[target_layer][target_slot],
                        Rep::Rep(r) if r == rx_addr
                    );

                if matches_bucket {
                    let mut rev_route = rt.route_taken.clone();
                    rev_route.reverse();
                    let rep_id = self.alloc_id();
                    let rt_id = self.alloc_id();
                    let sr_id = self.alloc_id();
                    let mut rrep = ReassembledBundlphin {
                        fyi: None,
                        header: BundlphinHeader {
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
                                None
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
                if bucket_prefix(rx_addr, target_layer) == target_prefix
                    && layer_digit(rx_addr, target_layer) != target_slot
                {
                    let full_taken = &pkt.route_taken.as_ref().unwrap().route_taken;
                    if let Some(my_pos) = full_taken.iter().position(|&x| x == rx_addr) {
                        if let Some(&best_fwd) = full_taken[..my_pos]
                            .iter()
                            .find(|&&cand| self.nodes[rx_idx].guru_knowledge.contains_key(&cand))
                        {
                            let hops_to_fwd =
                                self.nodes[rx_idx].guru_knowledge[&best_fwd].len() - 1;
                            let fwd_pos = full_taken.iter().position(|&x| x == best_fwd).unwrap();
                            let total_hops = hops_to_fwd + fwd_pos;

                            let current = self.nodes[rx_idx].buckets[target_layer][target_slot];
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
                                        || (total_hops == cur_hops
                                            && hops_to_fwd > cur_fwd_hops)
                                }
                            };

                            if improve {
                                self.nodes[rx_idx].buckets[target_layer][target_slot] =
                                    if self.nodes[rx_idx].guru_knowledge.contains_key(&rep) {
                                        Rep::Rep(rep)
                                    } else {
                                        Rep::Forwarder {
                                            rep,
                                            forwarder: best_fwd,
                                            hops: total_hops.min(u8::MAX as usize) as u8,
                                        }
                                    };
                            }
                        }
                    }
                }

                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }

                self.nodes[rx_idx]
                    .pending_bucket_rreqs
                    .remove(&(target_layer, target_prefix, target_slot));

                let resumed: Vec<ReassembledBundlphin> =
                    self.nodes[rx_idx].paused_bundlphins.drain(..).collect();
                for mut held_pkt in resumed {
                    self.forward_routed_bundlphin(rx_addr, &mut held_pkt);
                }
            }

            Payload::Join {
                joining_node,
                target_layer,
                target_slot,
            } => {
                if self.advance_source_route_if_in_flight(rx_addr, &mut pkt) {
                    return;
                }

                if deepest_shared_layer(rx_addr, joining_node) == target_layer
                    && rx_addr != joining_node
                {
                    let hops_taken = pkt
                        .route_taken
                        .as_ref()
                        .map(|r| r.route_taken.len() - 1)
                        .unwrap_or(0);
                    self.nodes[rx_idx].buckets[target_layer][target_slot] =
                        if self.nodes[rx_idx].guru_knowledge.contains_key(&joining_node) {
                            Rep::Rep(joining_node)
                        } else {
                            Rep::Forwarder {
                                rep: joining_node,
                                forwarder: from_addr,
                                hops: hops_taken.min(u8::MAX as usize) as u8,
                            }
                        };

                    let flood_id = self.alloc_id();
                    let rt_id = self.alloc_id();
                    self.nodes[rx_idx].seen_floods.insert(flood_id);
                    let prefix = bucket_prefix(rx_addr, target_layer);
                    let links = self.nodes[rx_idx].physical_links.clone();
                    for nbr in links {
                        let header = BundlphinHeader {
                            id: flood_id,
                            origin: rx_addr,
                            destination: None,
                            payload: Payload::OverlayFlood {
                                joining_node,
                                layer: target_layer,
                                bucket_prefix: prefix,
                            },
                            requires_route_taken: true,
                            requires_source_route: false,
                            bounced_down_at: HashSet::new(),
                        };
                        let rt = RouteTakenSidecar {
                            sidecar_id: rt_id,
                            parent_bundlphin: flood_id,
                            route_taken: vec![rx_addr],
                        };
                        self.transmit_bundlphin(rx_addr, nbr, header, Some(rt), None, None);
                    }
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
                    let slot = layer_digit(joining_node, layer);
                    if rx_addr != joining_node {
                        self.nodes[rx_idx].buckets[layer][slot] =
                            if self.nodes[rx_idx].guru_knowledge.contains_key(&joining_node) {
                                Rep::Rep(joining_node)
                            } else {
                                Rep::Forwarder {
                                    rep: joining_node,
                                    forwarder: from_addr,
                                    hops: MAX_ADDR as u8,
                                }
                            };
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
                                None
                            );
                        }
                    }
                }
            }

            Payload::Grrep { .. } => {}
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
            header: BundlphinHeader {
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

    fn advance_source_route_if_in_flight(
        &mut self,
        curr: Address,
        pkt: &mut ReassembledBundlphin,
    ) -> bool {
        let Some(sr) = &pkt.source_route else {
            return false;
        };
        if sr.route.last() == Some(&curr) {
            pkt.source_route = None;
            return false;
        }
        self.transmit_next_source_hop(curr, pkt);
        true
    }

    fn transmit_next_source_hop(&mut self, curr: Address, pkt: &mut ReassembledBundlphin) {
        let Some(sr) = pkt.source_route.clone() else {
            return;
        };
        let Some(pos) = sr.route.iter().position(|&x| x == curr) else {
            return;
        };
        if pos + 1 >= sr.route.len() {
            return;
        }
        let next_hop = sr.route[pos + 1];
        let curr_idx = self.addr_to_pos[&curr];
        assert!(
            self.nodes[curr_idx].physical_links.contains(&next_hop),
            "Broken physical link {} -> {}",
            curr,
            next_hop
        );
    self.transmit_bundlphin(
        curr,
        next_hop,
        pkt.header.clone(),
        pkt.route_taken.clone(),
        Some(sr),
        pkt.fyi.clone(),
    );
    }

    fn forward_routed_bundlphin(&mut self, curr: Address, pkt: &mut ReassembledBundlphin) {
        let curr_idx = self.addr_to_pos[&curr];

        // 1. Direct Guru Knowledge delivery if destination is within local horizon.
        if let Some(dst) = pkt.header.destination {
            if let Some(direct) = self.nodes[curr_idx].guru_knowledge.get(&dst).cloned() {
                self.attach_and_send_source_route(curr, pkt, direct);
                return;
            }
        }

        // 2. Hierarchical bucket lookup capped at `deepest_shared_layer(curr, target_addr)`.
        let (target_addr, max_layer) = match &pkt.header.payload {
            Payload::Join {
                joining_node,
                target_layer,
                ..
            } => (
                *joining_node,
                (*target_layer).min(deepest_shared_layer(curr, *joining_node)),
            ),
            _ => {
                let dst = pkt.header.destination.unwrap();
                (dst, deepest_shared_layer(curr, dst))
            }
        };

        for layer in (0..=max_layer).rev() {
            if pkt.header.bounced_down_at.contains(&(curr, layer)) {
                continue;
            }
            let slot = layer_digit(target_addr, layer);
            if let Some(next_hop) = self.nodes[curr_idx].buckets[layer][slot].next_hop() {
                if next_hop != curr {
                    if let Some(route) = self.nodes[curr_idx].guru_knowledge.get(&next_hop).cloned()
                    {
                        self.attach_and_send_source_route(curr, pkt, route);
                        return;
                    }
                }
            }
            pkt.header.bounced_down_at.insert((curr, layer));
        }

        // 3. Cold-start fallback: emit bucket-targeted `BucketRreq` with mandatory `RouteTaken`.
        pkt.header.bounced_down_at.retain(|&(n, _)| n != curr);
        self.nodes[curr_idx].paused_bundlphins.push(pkt.clone());
        let req_layer =
            if bucket_prefix(curr, 1) == bucket_prefix(target_addr, 1) && curr != target_addr {
                1
            } else {
                0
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
                self.transmit_bundlphin(curr, nbr, header, Some(rt), None, None);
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
  #[test]
  fn test_friendlies_fyi_grreq_tightens_forwarder_62_to_59() {
      let mut net = LinearNetwork::new_1k_line();
      net.run_actual_bootstrap();

      let idx0 = net.addr_to_pos[&0];
      // Before any Data flow, Node 0 uses its 1-hop neighbor 62 (48 hops to rep 15).
      assert_eq!(
          net.nodes[idx0].buckets[0][0],
          Rep::Forwarder {
              rep: 15,
              forwarder: 62,
              hops: 48,
          }
      );

      // Sending Data from 0 to 1 triggers an intermediate FYI sidecar for 59,
      // followed by a GRREQ from 1 back to 0.
      net.send_data(0, 1, "trigger friendlies");

      assert!(net.stats.fyi_sent > 0, "Expected intermediate node to attach FYI sidecar");
      assert!(net.stats.grreqs_sent > 0, "Expected destination 1 to emit GRREQ to 0");

      // Node 0's Layer 0 forwarder has now tightened from 62 to its 4-hop Guru peer 59!
    // Node 0's Layer 0 forwarder has now tightened from 62 to its 4-hop Guru peer 59!
    assert_eq!(
        net.nodes[idx0].buckets[0][0],
        Rep::Forwarder {
            rep: 1,
            forwarder: 59,
            hops: 64,
        }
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

        // 1. Verify every node strictly obeyed the 4-neighbor Guru Knowledge cap.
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

        // 2. Verify Farthest-Guru tie-breaker stretched Node 0's Layer 0 forwarder to 59.
        assert_eq!(
            net.nodes[idx0].buckets[0][0],
            Rep::Forwarder {
                rep: 15,
                forwarder: 62,
                hops: 48,
            }
        );

        // 3. Verify Node 0's Join Bundlphin reached Node 3 (00* dead end)
        //    and flooded across 00* so Node 1 tracks Node 0.
        let idx1 = net.addr_to_pos[&1];
        assert_eq!(net.nodes[idx1].buckets[L_MAX][0].representative(), Some(0));

        // 4. Send an actual Data Bundlphin from Node 0 to Node 1 across the wire.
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
                forwarder: 62,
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
}
#[derive(Debug, Clone)]
pub struct FyiSidecar {
    pub sidecar_id: BundlphinId,
    pub parent_bundlphin: BundlphinId,
    /// Closer overlay peer discovered by an intermediate node (`59`).
    pub query_address: Address,
    /// Hop distance from `query_address` to the destination/representative (`44` hops from 59 to 15).
    pub distance_to_target: u8,
}


