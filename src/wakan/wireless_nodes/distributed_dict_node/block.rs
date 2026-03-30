#![allow(dead_code)]
use std::collections::BTreeMap;

use super::NodeAddress;
use super::Path;

/// A Block holds the list of nodes that "keep track" of that block.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Block {
    pub (super) owners: Vec<NodeAddress>,
    // total_nodes keeps track of the number of nodes in the address range covered by the block.
    pub (super) total_nodes: u64,
}

impl Block {
    pub fn add_owner(&mut self, addr: NodeAddress) {
        if !self.owners.contains(&addr) {
            self.owners.push(addr);
        }
    }

    pub fn record_total_nodes(&mut self, total_nodes: u64) {
        self.total_nodes = total_nodes;
    }

    pub fn is_sparse(&self, threshold: u64) -> bool {
        self.total_nodes != 0 && self.total_nodes <= threshold
    }

    pub fn owner_count(&self) -> usize {
        self.owners.len()
    }

    /// Return a Path to any owner that we already know about in `tracked_nodes`.
    /// We try owners in order and return the first Path we find in `tracked_nodes`.
    pub fn get_path_to_a_owner<'a, 'b>(
        &'a self,
        tracked_nodes: &'b BTreeMap<NodeAddress, Path>,
    ) -> Option<&'b Path> {
        for &owner in &self.owners {
            if let Some(path) = tracked_nodes.get(&owner) {
                return Some(path);
            }
        }
        None
    }

    /// Helper: pick the owner closest by XOR to a target address (no path).
    pub fn best_owner_by_xor(&self, dest: NodeAddress) -> Option<NodeAddress> {
        self.owners.iter().copied().min_by_key(|&a| a ^ dest)
    }
}
