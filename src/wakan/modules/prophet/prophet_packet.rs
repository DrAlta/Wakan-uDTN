use crate::{
    wakan::modules::prophet::{BundleOfferEntry, BundleResponseEntry, ErrorCode, HelloFlag},
    wakan_sim::NodeId,
};

use super::{Bundle, BundleId};
#[derive(Debug, Clone)]
pub enum ProphetPacket {
    Hello {
        from: NodeId,
        version: u8,
        flag: HelloFlag,
        timer: u8, // RFC 6693 Hello timer in 100ms units
    },
    RibDict {
        from: NodeId,
        dict: Vec<NodeId>,
    },
    Rib {
        from: NodeId,
        entries: Vec<(u16, f64)>,
    },
    BundleOffer {
        from: NodeId,
        offers: Vec<BundleOfferEntry>,
    },
    BundleResponse {
        from: NodeId,
        responses: Vec<BundleResponseEntry>,
    },
    Data {
        from: NodeId,
        bundle: Bundle,
    },
    DataAck {
        from: NodeId,
        bundle_id: BundleId,
        success: bool,
    },
    Error {
        from: NodeId,
        code: ErrorCode,
    },
}
