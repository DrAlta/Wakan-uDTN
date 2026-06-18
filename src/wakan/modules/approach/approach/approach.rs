use std::collections::BTreeMap;

use crate::wakan_sim::Time;
use crate::Set;

pub struct Approach<NodeAddress> {
    pub node_id: NodeAddress,
    pub meetings_with_nodes: BTreeMap<NodeAddress, Set<Time>>,
}
