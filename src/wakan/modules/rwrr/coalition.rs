//! `Bundolphin` custody storage, `Rama Converge` coalition partitioning, 3-phase
//! `Spaghettification` Pod transfer state, and TTL-bounded leg memory for RwRR.

use crate::wakan::modules::rwrr::{
    config::RwrrConfig,
    packets::{BundleKind, Bundolphin, ConfluKey, TrajectoryBid},
};
use crate::wakan_sim::Time;
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
};

/// Byte size of a compact directory `ClaimStub` (`original_bundle_id + depot_node + target`).
pub const CLAIM_STUB_BYTES: usize = 24;

/// A single member's disjoint `Bundolphin` assignment inside a `Rama Converge` coalition.
#[derive(Debug, Clone, PartialEq)]
pub struct CoalitionSlice {
    /// 64-bit identifier of the assigned relay mule.
    pub peer_id: u64,
    /// Agreed `Conflu` meeting point (`Y`) for the `Rama Incident` transfer.
    pub handoff_conflu: Option<ConfluKey>,
    /// Shared downstream target `Conflu` (`Z`) toward which the entire coalition is routing.
    pub target_conflu: Option<ConfluKey>,
    /// Disjoint sequence indices of `Bundolphin`s assigned to this mule.
    pub assigned_seqs: Vec<u16>,
}

/// Partitions `held_seqs` across winning [`TrajectoryBid`]s that share the **same**
/// `(target_conflu, handoff_conflu)` goal, forming a unified `Rama Converge` coalition
/// so fragments of the same logical bundle are never scattered toward conflicting `Conflu`s.
///
/// Returns an empty `Vec` if no bidder strictly beats `holder_score + handoff_margin`
/// or meets `forge_threshold`.
pub fn partition_rama_converge_coalition(
    holder_id: u64,
    holder_score: f64,
    held_seqs: &[u16],
    bids: &[TrajectoryBid],
    cfg: &RwrrConfig,
) -> Vec<CoalitionSlice> {
    if held_seqs.is_empty() {
        return Vec::new();
    }

    // 1. Filter valid bids exceeding `forge_threshold` and `holder_score + handoff_margin`
    let mut valid: Vec<TrajectoryBid> = bids
        .iter()
        .copied()
        .filter(|b| {
            b.peer_id != holder_id
                && b.capacity_slots > 0
                && b.score >= cfg.forge_threshold
                && b.score > holder_score + cfg.handoff_margin
        })
        .collect();

    if valid.is_empty() {
        return Vec::new();
    }

    // 2. Pick the highest-scoring lead bid to anchor the coalition's shared `(target_conflu, handoff_conflu)`
    valid.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal));
    let anchor_target = valid[0].target_conflu;
    let anchor_handoff = valid[0].handoff_conflu;

    // 3. Retain co-aligned mules heading to the exact same `target_conflu` and `handoff_conflu`
    let mut aligned: Vec<TrajectoryBid> = valid
        .into_iter()
        .filter(|b| b.target_conflu == anchor_target && b.handoff_conflu == anchor_handoff)
        .collect();

    // Deduplicate by `peer_id` keeping each peer's strongest bid
    let mut seen_peers = HashSet::new();
    aligned.retain(|b| seen_peers.insert(b.peer_id));

    // 4. Slice `held_seqs` across the aligned coalition members up to each member's `capacity_slots`
    let mut cursor = 0usize;
    let mut slices = Vec::new();

    for member in aligned {
        if cursor >= held_seqs.len() {
            break;
        }
        let take = (member.capacity_slots as usize).min(held_seqs.len() - cursor);
        if take == 0 {
            continue;
        }
        let assigned_seqs = held_seqs[cursor..cursor + take].to_vec();
        cursor += take;

        slices.push(CoalitionSlice {
            peer_id: member.peer_id,
            handoff_conflu: member.handoff_conflu,
            target_conflu: member.target_conflu,
            assigned_seqs,
        });
    }

    slices
}

/// Tracks an outgoing 3-phase `Spaghettification` Pod transfer over Wi-Fi (`Source -> Sink`).
#[derive(Debug, Clone)]
pub struct OutgoingPod {
    /// Target relay peer or destination receiving this pod.
    pub peer_u64: u64,
    /// Logical bundle identifier.
    pub bundle_id: u64,
    /// Simulation timestamp after which this window expires.
    pub expires_at: Time,
    /// `true` once `ForgeAck` has been received over LoRa.
    pub ack_received: bool,
    /// Agreed `Conflu` meeting point (`None` for immediate local transfer).
    pub handoff_conflu: Option<ConfluKey>,
    /// Downstream target `Conflu` (`Z`) assigned to this leg.
    pub target_conflu: Option<ConfluKey>,
    /// `true` once Phase 1 (`PodManifest`) has been transmitted over Wi-Fi.
    pub manifest_sent: bool,
    /// Sequence indices of `Bundolphin`s in this pod awaiting `PodDespawnAck`.
    pub pending_seqs: Vec<u16>,
}

/// Tracks an incoming 3-phase `Spaghettification` Replica Manifest (`Sink` side).
#[derive(Debug, Clone)]
pub struct IncomingPodReplica {
    /// Sending peer transferring this pod.
    pub from_u64: u64,
    /// Agreed `Conflu` meeting point (`None` for immediate local transfer).
    pub handoff_conflu: Option<ConfluKey>,
    /// Expected `Bundolphin` sequence indices declared in Phase 1 (`PodManifest`).
    pub expected_seqs: HashSet<u16>,
    /// Sequence indices already received in Phase 2 (`BundolphinData`).
    pub received_seqs: HashSet<u16>,
    /// Expiration timestamp to clean up incomplete replicas after partial link drops.
    pub expires_at: Time,
}

/// Local TTL-bounded memory of `(bundle_id, target_conflu)` legs already handed off,
/// preventing ping-pong loops while permitting cul-de-sac bridge backtracking toward new goals.
#[derive(Debug, Clone, Default)]
pub struct LegMemory {
    entries: HashMap<(u64, ConfluKey), Time>,
}

impl LegMemory {
    /// Creates an empty [`LegMemory`].
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    /// Records that `bundle_id` was handed off toward `target_conflu` until `expires_at`.
    pub fn record(&mut self, bundle_id: u64, target_conflu: ConfluKey, expires_at: Time) {
        self.entries.insert((bundle_id, target_conflu), expires_at);
    }

    /// Returns `true` if `(bundle_id, target_conflu)` is currently suppressed.
    pub fn contains(&self, bundle_id: u64, target_conflu: &ConfluKey) -> bool {
        self.entries.contains_key(&(bundle_id, *target_conflu))
    }

    /// Purges expired leg records.
    pub fn retain_active(&mut self, now: Time) {
        self.entries.retain(|_, &mut exp| now <= exp);
    }
}

/// Manages local custody of [`Bundolphin`] units, buffer accounting, destination reassembly,
/// and `Rama Depot` `ClaimStub` emission.
#[derive(Debug, Clone, Default)]
pub struct CustodyStore {
    /// Active custody storage: `bundle_id -> (seq_idx -> Bundolphin)`.
    held: HashMap<u64, BTreeMap<u16, Bundolphin>>,
    /// Destination reassembly buffer: `bundle_id -> received seq_idx set`.
    reassembly: HashMap<u64, HashSet<u16>>,
    /// Completed logical `bundle_id`s (delivered to local application).
    delivered: HashSet<u64>,
    /// Monotonic local bundle sequence counter.
    next_seq: u64,
}

impl CustodyStore {
    /// Creates an empty [`CustodyStore`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Slices a newly originated message of `total_size_bytes` destined for `dst` into
    /// atomic [`Bundolphin`] packets and stores them in local custody.
    pub fn originate_bundle(
        &mut self,
        now: Time,
        src: u64,
        dst: u64,
        total_size_bytes: usize,
        cfg: &RwrrConfig,
    ) -> (u64, Vec<Bundolphin>) {
        let bundle_id = (src << 32) | (self.next_seq & 0xFFFF_FFFF);
        self.next_seq += 1;

        let max_unit = cfg.bundolphin_max_bytes.max(1);
        let count = total_size_bytes
            .max(1)
            .div_ceil(max_unit)
            .min(u16::MAX as usize) as u16;
        let mut remaining = total_size_bytes;
        let mut units = Vec::with_capacity(count as usize);

        let entry = self.held.entry(bundle_id).or_default();
        for seq_idx in 0..count {
            let chunk = if seq_idx + 1 == count {
                remaining
            } else {
                let c = remaining.min(max_unit);
                remaining = remaining.saturating_sub(c);
                c
            };
            let b = Bundolphin {
                bundle_id,
                seq_idx,
                total_bundolphins: count,
                src,
                dst,
                kind: BundleKind::Data,
                created_at: now,
                ttl: cfg.default_ttl,
                size_bytes: chunk,
                target_conflu: None,
            };
            entry.insert(seq_idx, b.clone());
            units.push(b);
        }

        (bundle_id, units)
    }

    /// Parks a heavy `Data` bundle at this node as a `Rama Depot` and creates a compact
    /// 24-byte `ClaimStub` [`Bundolphin`] routed toward `dst`'s likely `Conflu`s.
    pub fn emit_claim_stub(
        &mut self,
        now: Time,
        depot_node: u64,
        heavy_bundle_id: u64,
        //cfg: &RwrrConfig,
    ) -> Option<Bundolphin> {
        let sample = self.held.get(&heavy_bundle_id)?.values().next()?.clone();
        if sample.kind != BundleKind::Data {
            return None;
        }

        let stub_bundle_id = (depot_node << 32) | (self.next_seq & 0xFFFF_FFFF);
        self.next_seq += 1;

        let stub = Bundolphin {
            bundle_id: stub_bundle_id,
            seq_idx: 0,
            total_bundolphins: 1,
            src: depot_node,
            dst: sample.dst,
            kind: BundleKind::ClaimStub {
                original_bundle_id: heavy_bundle_id,
                depot_node,
            },
            created_at: now,
            ttl: sample.ttl,
            size_bytes: CLAIM_STUB_BYTES,
            target_conflu: None,
        };

        self.held
            .entry(stub_bundle_id)
            .or_default()
            .insert(0, stub.clone());
        Some(stub)
    }

    /// Total payload bytes currently held across all `Bundolphin`s in custody.
    pub fn used_bytes(&self) -> usize {
        self.held
            .values()
            .flat_map(|m| m.values())
            .map(|b| b.size_bytes)
            .sum()
    }

    /// Remaining free buffer bytes under `max_buffer_bytes`.
    pub fn free_bytes(&self, max_buffer_bytes: usize) -> usize {
        max_buffer_bytes.saturating_sub(self.used_bytes())
    }

    /// Acceptance probability factor in `[0.0, 1.0]` for admitting `incoming_bytes`.
    pub fn acceptance_factor(&self, incoming_bytes: usize, max_buffer_bytes: usize) -> f64 {
        let free = self.free_bytes(max_buffer_bytes);
        if free < incoming_bytes || max_buffer_bytes == 0 {
            return 0.0;
        }
        let post_free = (free - incoming_bytes) as f64;
        let cap = max_buffer_bytes as f64;
        0.10 + 0.90 * (post_free / cap).clamp(0.0, 1.0)
    }

    /// How many `Bundolphin`s of size `bundolphin_bytes` fit in free buffer space.
    pub fn capacity_slots(&self, bundolphin_bytes: usize, max_buffer_bytes: usize) -> u16 {
        let free = self.free_bytes(max_buffer_bytes);
        let unit = bundolphin_bytes.max(1);
        (free / unit).min(u16::MAX as usize) as u16
    }

    /// Returns `true` if `bundle_id` has been completely delivered to this node.
    pub fn is_delivered(&self, bundle_id: u64) -> bool {
        self.delivered.contains(&bundle_id)
    }

    /// Marks `bundle_id` delivered (e.g. from an overheard `DeliveryReceipt`) and purges
    /// any remaining local `Bundolphin`s or reassembly state.
    pub fn mark_delivered_and_purge(&mut self, bundle_id: u64) {
        self.delivered.insert(bundle_id);
        self.held.remove(&bundle_id);
        self.reassembly.remove(&bundle_id);
    }

    /// Evicts expired `Bundolphin`s across all held bundles.
    pub fn evict_expired(&mut self, now: Time) {
        self.held.retain(|_, seqs| {
            seqs.retain(|_, b| now.saturating_sub(b.created_at) < b.ttl);
            !seqs.is_empty()
        });
    }

    /// Returns all active logical `bundle_id`s currently held in custody.
    pub fn held_bundle_ids(&self) -> Vec<u64> {
        self.held.keys().copied().collect()
    }

    /// Returns a representative metadata sample and sorted held sequence indices for `bundle_id`.
    pub fn bundle_summary(&self, bundle_id: u64) -> Option<(Bundolphin, Vec<u16>, usize)> {
        let map = self.held.get(&bundle_id)?;
        let sample = map.values().next()?.clone();
        let seqs: Vec<u16> = map.keys().copied().collect();
        let total_bytes: usize = map.values().map(|b| b.size_bytes).sum();
        Some((sample, seqs, total_bytes))
    }

    /// Updates `target_conflu` across the specified sequence indices of `bundle_id`.
    pub fn set_target_conflu(
        &mut self,
        bundle_id: u64,
        seqs: &[u16],
        target_conflu: Option<ConfluKey>,
    ) {
        if let Some(map) = self.held.get_mut(&bundle_id) {
            for &seq in seqs {
                if let Some(b) = map.get_mut(&seq) {
                    b.target_conflu = target_conflu;
                }
            }
        }
    }

    /// Retrieves cloned [`Bundolphin`] packets for `seqs` to stream during Phase 2 transfer.
    pub fn get_bundolphins(&self, bundle_id: u64, seqs: &[u16]) -> Vec<Bundolphin> {
        let Some(map) = self.held.get(&bundle_id) else {
            return Vec::new();
        };
        seqs.iter()
            .filter_map(|seq| map.get(seq).cloned())
            .collect()
    }

    /// Despawns confirmed `Bundolphin` sequence indices upon receiving Phase 3 `PodDespawnAck`,
    /// removing the parent `bundle_id` entry once zero units remain.
    pub fn despawn_seqs(&mut self, bundle_id: u64, confirmed_seqs: &[u16]) {
        let mut empty = false;
        if let Some(map) = self.held.get_mut(&bundle_id) {
            for seq in confirmed_seqs {
                map.remove(seq);
            }
            empty = map.is_empty();
        }
        if empty {
            self.held.remove(&bundle_id);
        }
    }

    /// Accepts an incoming [`Bundolphin`] either for final destination reassembly (returning
    /// `Ok(true)` when all `total_bundolphins` have arrived) or into relay custody (`Ok(false)`),
    /// returning `Err(())` if relay buffer capacity is exhausted.
    pub fn receive_bundolphin(
        &mut self,
        local_id: u64,
        bundolphin: Bundolphin,
        max_buffer_bytes: usize,
    ) -> Result<bool, ()> {
        let bundle_id = bundolphin.bundle_id;
        if self.delivered.contains(&bundle_id) {
            return Ok(false);
        }

        if bundolphin.dst == local_id {
            let total = bundolphin.total_bundolphins;
            let entry = self.reassembly.entry(bundle_id).or_default();
            entry.insert(bundolphin.seq_idx);
            if entry.len() >= (total as usize) {
                self.reassembly.remove(&bundle_id);
                self.delivered.insert(bundle_id);
                return Ok(true);
            }
            return Ok(false);
        }

        // Relay custody: check duplicate or free buffer space
        if self
            .held
            .get(&bundle_id)
            .is_some_and(|m| m.contains_key(&bundolphin.seq_idx))
        {
            return Ok(false);
        }

        if self.free_bytes(max_buffer_bytes) < bundolphin.size_bytes {
            return Err(());
        }

        self.held
            .entry(bundle_id)
            .or_default()
            .insert(bundolphin.seq_idx, bundolphin);
        Ok(false)
    }
}
