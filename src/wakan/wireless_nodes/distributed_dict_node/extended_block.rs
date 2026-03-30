use crate::wakan::wireless_nodes::distributed_dict_node::{StartOfAddressRange, NodeAddress};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ExtendedBlock {
    pub (super) start: StartOfAddressRange,
    pub (super) width: u64,
    pub (super) nodes: Vec<NodeAddress>,
}

impl ExtendedBlock {
    pub fn new(start: StartOfAddressRange, width: u64, nodes: Vec<NodeAddress>) -> Self {
        Self { start, width, nodes }
    }

    pub fn end(&self) -> StartOfAddressRange {
        self.start.saturating_add(self.width)
    }

    pub fn contains(&self, address: NodeAddress) -> bool {
        let end = self.end();
        self.start <= address && address < end
    }

    pub fn overlaps_or_adjacent(&self, other: &Self) -> bool {
        let self_start = self.start;
        let self_end = self.end();
        let other_start = other.start;
        let other_end = other.end();

        self_start <= other_end && other_start <= self_end
    }

    pub fn normalize_nodes(&mut self) {
        self.nodes.sort_unstable();
        self.nodes.dedup();
    }

    pub fn merge_with(&mut self, other: Self) {
        let start = self.start.min(other.start);
        let end = self.end().max(other.end());
        self.start = start;
        self.width = end.saturating_sub(start);
        self.nodes.extend(other.nodes);
        self.normalize_nodes();
    }
    pub fn nodes_in_range(&self, start: StartOfAddressRange, width: u64) -> Vec<NodeAddress> {
        if width == 0 {
            println!("width is 0");
            return Vec::new();
        }
        let end = start.saturating_add(width);
        if !(self.start < end && self.end() > start) {
            println!("{}(self.start) < {end}(end) = {}\n{}(self.end()) > {start}(start) = {}", self.start, self.start < end, self.end(), self.end() > start);

            return Vec::new();
        };

        let mut nodes: Vec<NodeAddress> = self.nodes
            .iter()
            .filter_map(
                |node_address| 
                if node_address >= &start && node_address < &end {
                    println!("{node_address}(node_address) >= {start}(start) && <{end}(end)");
                    Some(node_address.clone())
                } else {
                    None
                }
            )
            .collect();

        nodes.sort_unstable();
        nodes.dedup();
        nodes
    }

}
