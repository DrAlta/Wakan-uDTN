use crate::wakan::wireless_nodes::inoscul_node::{
    Block, ExtendedBlock, NodeAddress};
use crate::wakan::wireless_nodes::inoscul_node::inoscul::LEVELS;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DistributedDict {
    // Dict stuff
    pub(super) levels: [[Block; 4]; LEVELS],
    pub(super) my_address: NodeAddress,
    pub(super) extended_blocks: Vec<ExtendedBlock>,
}
