use crate::wakan::{Time, modules::approach::ApproachPath};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ApproachPacket<NodeAddress> {
    QueryForApproach {
        address_of_node_being_queried: NodeAddress,
        with: NodeAddress,
        time: Time,
        path: ApproachPath<NodeAddress>,
    },
}