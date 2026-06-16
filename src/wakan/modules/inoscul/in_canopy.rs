use crate::wakan::wireless_nodes::inoscul_node::inoscul::get_start_address_of_block_address_is_in;
use crate::wakan::wireless_nodes::inoscul_node::{DistributedDict, NodeAddress};

impl DistributedDict {
    /// Check whether an address falls inside this node's canopy range.
    /// Adjust canopy size to your scheme; here we use 128 addresses as in your sketch.
    pub fn in_canopy(&self, address: NodeAddress) -> bool {
        get_start_address_of_block_address_is_in(self.my_address, 6).expect("we hard code the level we are check add it should only return none on an invalid level")
            == get_start_address_of_block_address_is_in(address, 6).expect("we hard code the level we are check add it should only return none on an invalid level")
    }
}
