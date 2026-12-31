use crate::{
    wakan::modules::{
        conflu::{CarrierBid, ConfluKey, ConfluSketch, PheromoneTrail},
        ocf::BundleTarget,
    },
    wakan_sim::NodeId,
};

/// Packets transmitted over the long-range, low-bandwidth Control Plane (e.g., LoRa).
#[derive(Debug, Clone)]
pub enum OcfControlPlanePacket<S: ConfluSketch> {
    LoRaBeacon {
        from: NodeId,
        from_u64: u64,
        subscribed_topics: Vec<u32>,
        trail: PheromoneTrail<S>,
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
        bid: CarrierBid<S>,
    },
    ForgeRendezvous {
        from: NodeId,
        from_u64: u64,
        to_u64: u64,
        bundle_id: u64,
        target_conflu: Option<ConfluKey<S>>,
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

impl<S: ConfluSketch> OcfControlPlanePacket<S> {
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
