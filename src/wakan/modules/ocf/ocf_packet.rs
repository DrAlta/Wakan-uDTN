use crate::wakan::modules::toroidal_dist_id::{
    CarrierBid, ConfluKey, PheromoneTrail, PrecisionTier, TruncatedDistId,
};
use crate::wakan_sim::{NodeId, Time};

/// Destination specification for an OCF bundle (either a specific node or a pub/sub topic).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BundleTarget {
    Node(u64),
    Topic(u32),
}

/// Bundle routed by `OcfRouter`.
#[derive(Debug, Clone)]
pub struct OcfBundle {
    pub id: u64,
    pub src: u64,
    pub target: BundleTarget,
    pub created_at: Time,
    pub ttl: Time,
    pub size_bytes: usize,
    /// Optional target Conflu hint attached by cooperative routing.
    pub target_conflu: Option<ConfluKey>,
}

/// Packets exchanged across Radio 0 (LoRa Control Plane) and Radio 1 (Wi-Fi Data Plane).
#[derive(Debug, Clone)]
pub enum OcfPacket {
    // --- LoRa Control Plane (Radio 0) ---
    /// Periodic presence beacon advertising subscribed topics and recent truncated pheromone trail.
    LoRaBeacon {
        from: NodeId,
        from_u64: u64,
        subscribed_topics: Vec<u32>,
        trail: PheromoneTrail,
    },
    /// Announces a bundle waiting for cooperative carrier evaluation inside the active Conflu.
    BundleAnnounce {
        from: NodeId,
        from_u64: u64,
        bundle_id: u64,
        target: BundleTarget,
    },
    /// Peer's cooperative bid for carrying `bundle_id` toward its target Conflu/Clique.
    BidReply {
        from: NodeId,
        from_u64: u64,
        bundle_id: u64,
        bid: CarrierBid,
    },
    /// Forges a Wi-Fi rendezvous between `from` and `to` for `bundle_id`.
    ForgeRendezvous {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle_id: u64,
        target_conflu: Option<ConfluKey>,
    },
    /// Confirms Wi-Fi radio readiness to receive `bundle_id`.
    ForgeAck {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle_id: u64,
    },
    /// LoRa delivery receipt (Despawn signal) so custodians purge delivered copies.
    DeliveryReceipt { from: NodeId, bundle_id: u64 },

    // --- Wi-Fi Data Plane (Radio 1) ---
    /// Bulk bundle payload transmitted only after a contact is forged.
    WiFiData {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle: OcfBundle,
    },
    /// Wi-Fi data acknowledgment committing custody transfer (`Spaghettification` Phase 3).
    WiFiDataAck {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle_id: u64,
    },
}
impl OcfPacket {
    /// Returns `true` if this frame travels over the short-range Wi-Fi data plane,
    /// or `false` if it travels over the long-range LoRa control plane.
    pub fn is_wifi(&self) -> bool {
        matches!(
            self,
            OcfPacket::WiFiData { .. } | OcfPacket::WiFiDataAck { .. }
        )
    }
}
/// Helper to build a distance-truncated `TruncatedDistId` for wire framing.
pub fn pack_conflu_hint(key: ConfluKey, hops: usize) -> TruncatedDistId {
    key.truncate_to(PrecisionTier::for_hop_distance(hops))
}
