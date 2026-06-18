use super::super::LocalMinimumClusterNode;
use crate::wakan::Parent;
use crate::wakan_sim::NodeId;
impl Parent for LocalMinimumClusterNode {
    fn get_parent(&self) -> Option<NodeId> {
        self.parent_maybe.clone()
    }
}
