#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProphetPacket<NodeAddress> {
    HandShake{
        origin: NodeAddress,
    },
}