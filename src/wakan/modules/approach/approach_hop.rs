#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ApproachHop<NodeAddress>{
 low_node_id: NodeAddress,
 high_node_id: NodeAddress,
}
impl<NodeAddress: Ord> ApproachHop<NodeAddress> {
    pub fn new(low_node_id: NodeAddress, high_node_id: NodeAddress) -> Self {
        let (low_node_id, high_node_id) = if low_node_id <= high_node_id {
            (low_node_id, high_node_id)
        } else {
            (high_node_id, low_node_id)
        };
        Self {
            low_node_id,
            high_node_id,
        }
    }
}
