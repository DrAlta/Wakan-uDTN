//! Control Plane (LoRa) and `Rama Incident` Data Plane (Wi-Fi) packet definitions for RwRR.
//!
//! - **Control Plane ([`RwrrControlPacket`]):** Uses minimal [`Heartbeat`](RwrrControlPacket::Heartbeat)
//!   pings, one-time [`ConfluGreeting`](RwrrControlPacket::ConfluGreeting) broadcasts (eavesdropped
//!   by co-present nodes to track live `Rama Drove` capacity), Bundle-level trajectory auctions
//!   ([`BundleAnnounce`](RwrrControlPacket::BundleAnnounce) / [`BidReply`](RwrrControlPacket::BidReply)),
//!   coalition rendezvous scheduling ([`ForgeRendezvous`](RwrrControlPacket::ForgeRendezvous) /
//!   [`ForgeAck`](RwrrControlPacket::ForgeAck)), and Depot [`PickupRequest`](RwrrControlPacket::PickupRequest) pulls.
//! - **Data Plane ([`RwrrMulePacket`]):** Executes 3-phase `Spaghettification` transfers over Wi-Fi:
//!   1. [`PodManifest`](RwrrMulePacket::PodManifest) (Replica manifest of assigned `Bundolphin` slices)
//!   2. [`BundolphinData`](RwrrMulePacket::BundolphinData) ("String of Pearls" individual packet stream)
//!   3. [`PodDespawnAck`](RwrrMulePacket::PodDespawnAck) (Custody commit & selective source despawn)

use crate::{
    wakan::modules::frac_min_hash::{PrecisionTier, TruncatedFmhId},
    wakan_sim::{NodeId, Time},
};

/// Canonical 64-bit (`4 × 16-bit`) FracMinHash identifier indexing `Conflu` vertices.
pub type ConfluKey = TruncatedFmhId;

/// A single hop inside a multi-hop pheromone trail advertised during `Conflu` greetings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PheromoneHop {
    /// Distance-truncated FracMinHash identifier of the `Conflu` at this hop.
    pub conflu: TruncatedFmhId,
    /// Transition likelihood along the edge entering this hop in `(0.0, 1.0]`.
    pub likelihood: f64,
}

/// Ordered sequence of `Conflu` encounters (`C_0 -> C_1 -> ... -> C_tail`).
#[derive(Debug, Clone, PartialEq)]
pub struct PheromoneTrail {
    /// Hops ordered from oldest (`0`) to most recent (`len - 1`).
    pub hops: Vec<PheromoneHop>,
}

impl PheromoneTrail {
    /// Wraps a sequence of [`PheromoneHop`]s into a [`PheromoneTrail`].
    pub fn new(hops: Vec<PheromoneHop>) -> Self {
        Self { hops }
    }

    /// Quantizes each hop according to its distance from the trail's tail (`0..=1 -> 64b`,
    /// `2..=5 -> 48b`, `6..=13 -> 32b`, `14+ -> 16b`) for compact wire transmission.
    pub fn truncate_by_hop_distance(&self) -> Self {
        let len = self.hops.len();
        let hops = self
            .hops
            .iter()
            .enumerate()
            .map(|(idx, hop)| {
                let hops_from_tail = len.saturating_sub(1 + idx);
                let tier = PrecisionTier::for_hop_distance(hops_from_tail);
                PheromoneHop {
                    conflu: hop.conflu.truncate_to(tier),
                    likelihood: hop.likelihood,
                }
            })
            .collect();
        Self { hops }
    }
}

/// Distinguishes full application payload bundles from lightweight directory Claim Stubs
/// parked at likely destination `Conflu`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundleKind {
    /// Full application data payload sliced into `total_bundolphins` atomic units.
    Data,
    /// Compact 24-byte directory pointer telling the destination which `Rama Depot` node
    /// holds the heavy payload so the destination can pull it directly.
    ClaimStub {
        /// Identifier of the heavy `Data` bundle resting at the Depot.
        original_bundle_id: u64,
        /// 64-bit node ID of the Depot custodian holding the heavy payload.
        depot_node: u64,
    },
}

/// Atomic packet unit (`"pearl"`) belonging to a logical RwRR Bundle.
///
/// Bundles are negotiated at the whole-bundle level by a `Rama Converge` coalition so all
/// `Bundolphin`s of a bundle route toward the same `target_conflu`, while physical custody and
/// Wi-Fi `Spaghettification` transfers operate at `Bundolphin` granularity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundolphin {
    /// Globally unique identifier of the parent logical bundle (`(src_u64 << 32) | seq`).
    pub bundle_id: u64,
    /// Zero-based sequence index of this `Bundolphin` within the parent bundle (`0..total_bundolphins`).
    pub seq_idx: u16,
    /// Total number of `Bundolphin`s required to reassemble the parent bundle at the destination.
    pub total_bundolphins: u16,
    /// 64-bit node identifier of the original bundle creator.
    pub src: u64,
    /// 64-bit node identifier of the unicast destination.
    pub dst: u64,
    /// Whether this unit belongs to a full `Data` payload or a `ClaimStub`.
    pub kind: BundleKind,
    /// Simulation timestamp when the parent bundle was created.
    pub created_at: Time,
    /// Time-to-live duration before expiration.
    pub ttl: Time,
    /// Payload size in bytes carried by this individual `Bundolphin`.
    pub size_bytes: usize,
    /// Agreed downstream target `Conflu` toward which the carrying `Rama Converge` is routing.
    pub target_conflu: Option<ConfluKey>,
}

/// A peer's cooperative trajectory bid announced in response to [`RwrrControlPacket::BundleAnnounce`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrajectoryBid {
    /// 64-bit identifier of the bidding mule.
    pub peer_id: u64,
    /// Buffer-weighted end-to-end delivery score via `handoff_conflu -> target_conflu`.
    pub score: f64,
    /// Agreed `Conflu` meeting point (`Y`) where the carrier and bidder will execute the
    /// `Rama Incident` transfer (`None` if already co-located).
    pub handoff_conflu: Option<ConfluKey>,
    /// Downstream destination `Conflu` (`Z`) toward which this bidder is routing the bundle.
    pub target_conflu: Option<ConfluKey>,
    /// Number of `Bundolphin`s of this bundle the bidder has free buffer space to accept,
    /// enabling multi-mule `Rama Converge` coalition partitioning.
    pub capacity_slots: u16,
}

/// Packets transmitted over the long-range, low-bandwidth Control Plane (LoRa).
#[derive(Debug, Clone)]
pub enum RwrrControlPacket {
    /// Minimal `"I'm still here"` keep-alive ping emitted every `heartbeat_interval`.
    Heartbeat { from: NodeId, from_u64: u64 },
    /// One-time state broadcast emitted when a new neighbor joins a `Conflu`, eavesdropped
    /// by all co-present peers to update pheromone trails and live `Rama Drove` free capacity.
    ConfluGreeting {
        from: NodeId,
        from_u64: u64,
        trail: PheromoneTrail,
        free_buffer_bytes: usize,
    },
    /// Bundle-level trajectory auction soliciting a `Rama Converge` coalition across the
    /// carrier's top upcoming `Conflu`s.
    BundleAnnounce {
        from: NodeId,
        from_u64: u64,
        bundle_id: u64,
        dst: u64,
        /// Number of `Bundolphin`s the carrier currently holds and wants to route.
        held_bundolphins: u16,
        /// Maximum byte size of an individual `Bundolphin` in this bundle.
        bundolphin_bytes: usize,
        /// Carrier's own effective delivery score (discounted when in `Rama Depot` offload mode).
        holder_score: f64,
        /// Top upcoming `Conflu` meeting points `(Y_i, p_carrier(Y_i))` in the carrier's cycle.
        handoff_conflus: Vec<(TruncatedFmhId, f64)>,
    },
    /// Trajectory and buffer-capacity bid from a listening mule able to improve delivery.
    BidReply {
        from: NodeId,
        from_u64: u64,
        bundle_id: u64,
        bid: TrajectoryBid,
    },
    /// Schedules a `Rama Incident` Wi-Fi transfer at `handoff_conflu` for a specific coalition
    /// slice of `Bundolphin` sequence indices (`assigned_seqs`).
    ForgeRendezvous {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle_id: u64,
        handoff_conflu: Option<ConfluKey>,
        target_conflu: Option<ConfluKey>,
        /// Disjoint list of `Bundolphin` sequence indices assigned to `to_u64` within the
        /// `Rama Converge` coalition.
        assigned_seqs: Vec<u16>,
    },
    /// Confirms that `from_u64` has armed its `Rama Incident` rendezvous window for `bundle_id`.
    ForgeAck {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle_id: u64,
    },
    /// Targeted pull request sent by a destination after receiving a `ClaimStub`, asking
    /// `to_depot` to schedule a pickup rendezvous for `bundle_id`.
    PickupRequest {
        from: NodeId,
        from_u64: u64,
        to_depot: u64,
        bundle_id: u64,
        /// Candidate `Conflu` meeting points `(Y_i, p_dst(Y_i))` proposed by the destination.
        pickup_conflus: Vec<(TruncatedFmhId, f64)>,
    },
    /// End-to-end delivery confirmation (eavesdropped by all peers in range to purge copies).
    DeliveryReceipt {
        from: NodeId,
        from_u64: u64,
        bundle_id: u64,
    },
}

impl RwrrControlPacket {
    /// Returns the simulator [`NodeId`] of the packet sender.
    pub fn sender(&self) -> &NodeId {
        match self {
            Self::Heartbeat { from, .. }
            | Self::ConfluGreeting { from, .. }
            | Self::BundleAnnounce { from, .. }
            | Self::BidReply { from, .. }
            | Self::ForgeRendezvous { from, .. }
            | Self::ForgeAck { from, .. }
            | Self::PickupRequest { from, .. }
            | Self::DeliveryReceipt { from, .. } => from,
        }
    }
}

/// Packets transmitted over the high-speed, on-demand `Rama Incident` Data Plane (Wi-Fi)
/// implementing 3-phase `Spaghettification` custody transfers.
#[derive(Debug, Clone)]
pub enum RwrrMulePacket {
    /// **Spaghettification Phase 1 (Replica Manifest):** Sent when a `Rama Incident` opens,
    /// informing the sink of the expected `Bundolphin` sequence indices for `bundle_id` so it
    /// can allocate temporary replica custody records.
    PodManifest {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle_id: u64,
        expected_seqs: Vec<u16>,
    },
    /// **Spaghettification Phase 2 (String of Pearls):** Transfers an individual [`Bundolphin`]
    /// unit over Wi-Fi.
    BundolphinData {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundolphin: Bundolphin,
    },
    /// **Spaghettification Phase 3 (Despawn / Commit Custody):** Confirms receipt of specific
    /// `Bundolphin` sequence indices (`received_seqs`) so the sender safely despawns only the
    /// confirmed pearls (preserving partial custody if the Wi-Fi link drops mid-pod).
    PodDespawnAck {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle_id: u64,
        received_seqs: Vec<u16>,
    },
}

impl RwrrMulePacket {
    /// Returns the simulator [`NodeId`] of the packet sender.
    pub fn sender(&self) -> &NodeId {
        match self {
            Self::PodManifest { from, .. }
            | Self::BundolphinData { from, .. }
            | Self::PodDespawnAck { from, .. } => from,
        }
    }
}
