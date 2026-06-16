use std::collections::BTreeMap;

use crate::wakan::wireless_nodes::inoscul_node::{DistributedDict, NodeAddress, Path};
use crate::wakan::wireless_nodes::inoscul_node::inoscul::{LEVELS, get_index_into_block, get_start_address_of_block_address_is_in};

impl DistributedDict {
    /// Find the next Path toward `address` according to:
    /// 1. If we have a direct tracked path, return it.
    /// 2. If address is inside our canopy but not tracked, return None (node offline).
    /// 3. Search levels from fine to coarse; if a block has owners and we know a path to one, return it.
    /// Returns Some(Path) when we can forward along a known intra-block chain,
    /// or None when the node is expected to be in our canopy but we have no record.
    pub fn find_next_path<'a, 'b>(
        &'a self,
        address: NodeAddress, 
        tracked_nodes: &'b BTreeMap<NodeAddress, Path>,
) -> Option<&'b Path> {
        // 1) direct tracked path
        if let Some(path) = tracked_nodes.get(&address) {
            return Some(path);
        }

        // 2) canopy check: if address is in canopy but not tracked, treat as offline
        if self.in_canopy(address) {
            return None;
        }
        
        // 3) check the our volume of the dictionay
        for level in (0..LEVELS).rev() {
            if get_start_address_of_block_address_is_in(address, level) == get_start_address_of_block_address_is_in(self.my_address, level) {
                let block = &self.levels[level];
                let idx = get_index_into_block(address, level);
                let bucket = &block[idx];
                return bucket.get_path_to_a_owner(tracked_nodes)
            };
        }

        // Nothing known
        None
    }
}
