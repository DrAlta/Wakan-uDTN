//! Data/Mule plane bundle and Wi-Fi transfer frame definitions for OCF.

use crate::{
    wakan::modules::{
        conflu::ConfluKey,
        frac_min_hash::{FracMinHashId, PrecisionTier, TruncatedFmhId},
        ocf::BundleTarget,
    },
    wakan_sim::{NodeId, Time},
};

/// Bundle routed by [`super::OcfRouter`] over the on-demand Wi-Fi mule plane.
#[derive(Debug, Clone)]
pub struct OcfBundle {
    /// Globally unique bundle identifier (`(src_u64 << 32) | seq`).
    pub id: u64,
    /// 64-bit node identifier of the original bundle creator.
    pub src: u64,
    /// Destination specification (either a unicast node or a pub/sub topic).
    pub target: BundleTarget,
    /// Simulation timestamp when the bundle was created.
    pub created_at: Time,
    /// Time-to-live duration before the bundle expires.
    pub ttl: Time,
    /// Payload size in bytes.
    pub size_bytes: usize,
    /// Optional target `Conflu` key selected by the forwarding carrier.
    pub target_conflu: Option<ConfluKey>,
    /// Fixed 8-byte (`Bits64`) FracMinHash sketch of custodians that have already carried
    /// this bundle, preventing multi-hop routing loops without inflating LoRa headers.
    pub visited_custodians: TruncatedFmhId,
}

impl OcfBundle {
    /// Records `node_id` into `visited_custodians` by merging its hash into the 8-byte sketch.
    pub fn record_custodian(&mut self, node_id: u64) {
        let mut sketch = self.visited_custodians.rehydrate();
        if let Some(node_sketch) = FracMinHashId::from_nodes([node_id]) {
            sketch.merge_union(&node_sketch);
        }
        self.visited_custodians = TruncatedFmhId::from_sketch(&sketch, PrecisionTier::Bits64);
    }

    /// Returns `true` if `node_id` is likely already present in `visited_custodians`.
    pub fn has_visited_custodian(&self, node_id: u64) -> bool {
        let Some(node_sketch) = FracMinHashId::from_nodes([node_id]) else {
            return false;
        };
        let node_q = TruncatedFmhId::from_sketch(&node_sketch, PrecisionTier::Bits64);
        node_q.containment(&self.visited_custodians) >= 0.99
    }
}

/// Packets transmitted over the high-speed, on-demand Data / Mule Plane (e.g., Wi-Fi).
#[derive(Debug, Clone)]
pub enum OcfMulePacket {
    /// Transfers custody of an [`OcfBundle`] across a confirmed Wi-Fi rendezvous window.
    WiFiData {
        /// Simulator node ID of the sender.
        from: NodeId,
        /// 64-bit numeric ID of the sender.
        from_u64: u64,
        /// 64-bit numeric ID of the intended recipient.
        to_u64: u64,
        /// Bundle payload and routing metadata.
        bundle: OcfBundle,
    },
    /// Acknowledges receipt and custody commit of `bundle_id` over Wi-Fi.
    WiFiDataAck {
        /// Simulator node ID of the acknowledging receiver.
        from: NodeId,
        /// 64-bit numeric ID of the acknowledging receiver.
        from_u64: u64,
        /// 64-bit numeric ID of the previous custodian.
        to_u64: u64,
        /// Identifier of the committed bundle.
        bundle_id: u64,
    },
}

impl OcfMulePacket {
    /// Returns the simulator [`NodeId`] of the packet sender.
    pub fn sender(&self) -> &NodeId {
        match self {
            Self::WiFiData { from, .. } | Self::WiFiDataAck { from, .. } => from,
        }
    }
}
    