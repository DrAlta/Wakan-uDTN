use std::fmt;

use crate::wakan::wireless_nodes::distributed_dict_node::NodeAddress;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DistributedDictPacket {
    Hello { source: NodeAddress },
}

impl fmt::Display for DistributedDictPacket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DistributedDictPacket::Hello { source } => {
                write!(
                    f,
                    "Hello{{source:{source}}}",
                )
            }
        }
    }
}
