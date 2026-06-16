use std::array;

use crate::wakan::wireless_nodes::inoscul_node::{
    Block, DistributedDict, ExtendedBlock, NodeAddress
};
use crate::wakan::wireless_nodes::inoscul_node::inoscul::StartOfAddressRange;

impl DistributedDict {
    pub fn new(my_address: NodeAddress) -> Self {
        Self {
            levels: array::from_fn(|_| array::from_fn(|_| Block::default())),
            my_address,
            extended_blocks: Vec::new(),
        }
    }

    pub fn add_extended_block(
        &mut self,
        start: StartOfAddressRange,
        width: u64,
        nodes: Vec<NodeAddress>,
    ) {
        if width == 0 {
            return;
        }

        let mut merged_block = ExtendedBlock::new(start, width, nodes);
        merged_block.normalize_nodes();

        let mut i = 0;
        while i < self.extended_blocks.len() {
            if merged_block.overlaps_or_adjacent(&self.extended_blocks[i]) {
                let other = self.extended_blocks.remove(i);
                merged_block.merge_with(other);
                continue;
            }
            i += 1;
        }

        self.extended_blocks.push(merged_block);
        self.extended_blocks.sort_by_key(|block| block.start);
    }

    pub fn find_extended_block(&self, address: NodeAddress) -> Option<&ExtendedBlock> {
        self.extended_blocks.iter().find(|block| block.contains(address))
    }

    pub fn track_sparse_block(
        &mut self,
        start: StartOfAddressRange,
        width: u64,
        block: &Block,
        threshold: u64,
    ) {
        if block.is_sparse(threshold) {
            self.add_extended_block(start, width, block.owners.clone());
        }
    }
}
