use std::{array, collections::BTreeMap};

use crate::wakan::wireless_nodes::distributed_dict_node::{
    Block, DistributedDict, ExtendedBlock, NodeAddress, Path, ROOT_SIZE, LEVELS, LEVEL_BUCKETS,
    StartOfAddressRange,
};

impl DistributedDict {
    pub fn new(canopy_start: StartOfAddressRange) -> Self {
        Self {
            root: array::from_fn(|_| Block::default()),
            levels: array::from_fn(|_| array::from_fn(|_| (0u64, Block::default()))),
            canopy: canopy_start,
            tracked_nodes: BTreeMap::new(),
            extended_blocks: Vec::new(),
        }
    }

    pub fn add_root_owner(&mut self, idx: usize, owner: NodeAddress) {
        if idx < ROOT_SIZE {
            self.root[idx].add_owner(owner);
        }
    }

    pub fn add_level_owner(
        &mut self,
        level: usize,
        idx: usize,
        start: StartOfAddressRange,
        owner: NodeAddress,
    ) {
        if level < LEVELS && idx < LEVEL_BUCKETS {
            self.levels[level][idx].0 = start;
            self.levels[level][idx].1.add_owner(owner);
        }
    }

    pub fn add_tracked_node(&mut self, node: NodeAddress, path: Path) {
        self.tracked_nodes.insert(node, path);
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
