use std::collections::BTreeMap;

use crate::{Set, wakan::Time};

pub struct Approach<NodeAddress> {
    pub node_id: NodeAddress,
    pub meetings_with_nodes: BTreeMap<NodeAddress, Set<Time>>,
}
