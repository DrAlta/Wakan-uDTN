use std::fmt;

use crate::wakan::NodeId;

use super::Bundle;


/// All packet types used by the PRoPHETv2 router
#[derive(Debug, Clone)]
pub enum ProphetPacket {
    /// Neighbor discovery / contact indication
    Hello {
        from: NodeId,
    },
    /// Routing information base (delivery predictabilities)
    RIB {
        from: NodeId,
        preds: Vec<(NodeId, f64)>,
    },
    /// Data bundle being forwarded
    Data {
        from: NodeId,
        bundle: Bundle,
    },
}

impl fmt::Display for ProphetPacket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProphetPacket::Hello { from } => {
                write!(f, "Hello(from={})", from.0)
            }
            ProphetPacket::RIB { from, preds } => {
                write!(f, "RIB(from={}, {} entries)", from.0, preds.len())
            }
            ProphetPacket::Data { from, bundle } => {
                write!(
                    f,
                    "Data(from={}, bundle_id={}, src={}, dst={})",
                    from.0, (bundle.id).0, (bundle.src).0, (bundle.dst).0
                )
            }
        }
    }
}
