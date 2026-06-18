use crate::wakan_sim::{NodeId, Parent};

use super::super::ScomsTreeNode;

impl Parent for ScomsTreeNode {
    fn get_parent(&self) -> Option<NodeId> {
        self.parent_maybe.clone()
    }
}
