#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ApproachHop<NodeAddress> {
    low_node_id: NodeAddress,
    high_node_id: NodeAddress,
}
impl<NodeAddress: Ord> ApproachHop<NodeAddress> {
    pub fn new(a_node_id: NodeAddress, b_node_id: NodeAddress) -> Self {
        let (low_node_id, high_node_id) = if a_node_id <= b_node_id {
            (a_node_id, b_node_id)
        } else {
            (b_node_id, a_node_id)
        };
        Self {
            low_node_id,
            high_node_id,
        }
    }
}
