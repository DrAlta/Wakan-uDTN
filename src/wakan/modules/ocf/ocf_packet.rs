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
    pub target_conflu: Option<ConfluKey>,
}

/// Packets transmitted over the long-range, low-bandwidth Control Plane (e.g., LoRa).
#[derive(Debug, Clone)]
pub enum OcfControlPlanePacket {
    LoRaBeacon {
        from: NodeId,
        from_u64: u64,
        subscribed_topics: Vec<u32>,
        trail: PheromoneTrail,
    },
    BundleAnnounce {
        from: NodeId,
        from_u64: u64,
        bundle_id: u64,
        target: BundleTarget,
    },
    BidReply {
        from: NodeId,
        from_u64: u64,
        bundle_id: u64,
        bid: CarrierBid,
    },
    ForgeRendezvous {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle_id: u64,
        target_conflu: Option<ConfluKey>,
    },
    ForgeAck {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle_id: u64,
    },
    DeliveryReceipt {
        from: NodeId,
        bundle_id: u64,
    },
}

impl OcfControlPlanePacket {
    pub fn sender(&self) -> &NodeId {
        match self {
            Self::LoRaBeacon { from, .. }
            | Self::BundleAnnounce { from, .. }
            | Self::BidReply { from, .. }
            | Self::ForgeRendezvous { from, .. }
            | Self::ForgeAck { from, .. }
            | Self::DeliveryReceipt { from, .. } => from,
        }
    }
}

/// Packets transmitted over the high-speed, on-demand Data / Mule Plane (e.g., Wi-Fi).
#[derive(Debug, Clone)]
pub enum OcfMulePacket {
    WiFiData {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle: OcfBundle,
    },
    WiFiDataAck {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle_id: u64,
    },
}

impl OcfMulePacket {
    pub fn sender(&self) -> &NodeId {
        match self {
            Self::WiFiData { from, .. } | Self::WiFiDataAck { from, .. } => from,
        }
    }
}

pub fn pack_conflu_hint(key: ConfluKey, hops: usize) -> TruncatedDistId {
    key.truncate_to(PrecisionTier::for_hop_distance(hops))
}
