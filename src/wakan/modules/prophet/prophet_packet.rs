use crate::wakan_sim::NodeId;

use super::{Bundle, BundleId};

#[derive(Debug, Clone)]
pub enum ProphetPacket {
    Hello {
        from: NodeId,
        version: u8,
    },
    RibDict {
        from: NodeId,
        // For simplicity, we just send NodeId list as "dictionary"
        dict: Vec<NodeId>,
    },
    Rib {
        from: NodeId,
        // (index in dict, predictability)
        entries: Vec<(u16, f64)>,
    },
    BundleOffer {
        from: NodeId,
        // bundle ids being offered
        bundles: Vec<BundleId>,
    },
    BundleResponse {
        from: NodeId,
        // which bundles we accept
        accepted: Vec<BundleId>,
    },
    Data {
        from: NodeId,
        bundle: Bundle,
    },
    Error {
        from: NodeId,
        code: u16,
    },
}
