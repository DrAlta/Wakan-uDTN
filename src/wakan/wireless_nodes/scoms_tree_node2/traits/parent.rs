use super::super::ScomsTreeNode;
use crate::wakan::Parent;
use crate::wakan_sim::NodeId;

impl Parent for ScomsTreeNode {
    fn get_parent(&self) -> Option<NodeId> {
        self.parent_maybe.clone()
    }
}
