use crate::wakan_sim::{NodeId, Parent};

use super::super::LocalMinimumClusterNode;

impl Parent for LocalMinimumClusterNode {
    fn get_parent(&self) -> Option<NodeId> {
        self.parent_maybe.clone()
    }
}
