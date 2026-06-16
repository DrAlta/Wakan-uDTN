/*
http://altaserver.local/mediawiki/index.php/Wakan:Inosculated_Tree_Routing#The_Inoscul_Overlay

//! I need to change this to use 4 entries for level as the it the optimal
//! number that allows 64 bit address to use 128 entries on a minimun of 1k
//! bytes for a node's volume of the dict
//!
//! even ip6 would have a min dict of 4k bytes
/*
I had the idea for a distributed dictionary for the routing on Wakan. basically the address space is divides in 128 chucks that are kept track of by a node, then those node are groups into 128 that a node keeps track ok to each node is keeping tracks of 128 * number_of_level. for reason the lowest level is 256 root nodes then 128 node for each level above that it's 8 levels so it's only 1028 nodes that each node has to keep track off then it forwards the packet to the highs level node tht it knows of their cover the range of the address space that the address the packet it addressed to is in.

nodes have a max_hop variable and they rebroadcast announcement that have traveled less than that number of hops. Nodes can broadcast as request for announcements that requested max_hops decreases with each forward when a node receives one of these, it checks if its current max hop is less than the requested one and if sets it's mac_hop to the requested and transmits the request to its neighbors. their are mechanism so that the node's max hops decreases so that if it doesn't keep getting requests it'll go back to the default.

the announcement rebroadcast thing is because a node might to far way from a node that keeps tack of a block.

I'm still working on the intralevel routing. nodes should keep tack of nodes that keep track of the same blocks as it does

my idea was that is doesn't need to keep track of the full path to the nodes in the block just the path along nodes that keep track of that block to the closests one of those to the node which would keep track of the path from itself to the node

this has the advantage as a node only needs minimum amount of memory to participate but if is does have more memory available to it is have use that additional memory to improve the routing by keeping track of more blocks
IF the node address in is the range of the canopy it's tracking is looks for the NodeAddress in self.tracked_nodes and it should find it is it's on the network if ti can't it can return a 'node is off line' response

=update=
==Node Types and State==
Active Nodes: Belong to the special subset. They initiate and maintain discovery.
Passive Nodes: All other nodes. They act as simple packet forwarders.

==node discovery==

When an Active node announces itself it sends an Announce packet that contains the path the node has taken with just its own id in the path

when I node receives an Announce packet it first checks if the path stored in the back in shorter than the nodes' Hop_limit if it not then checks if it's id is in the path the packet has taken, if it not in the path it appends its id to the path and rebroadcasts the packet


*/

// types
mod distributed_dict;
pub use distributed_dict::DistributedDict;

//methods
mod block_width_at_level_minus_one;
pub use block_width_at_level_minus_one::block_width_at_level_minus_one;
mod find_next_path;
mod get_index_into_block;
pub use get_index_into_block::get_index_into_block;
mod get_start_address_of_block_address_is_in;
pub use get_start_address_of_block_address_is_in::get_start_address_of_block_address_is_in;
mod in_canopy;
mod new;

#[cfg(test)]
mod tests;

pub type NodeAddress = u64;
pub type StartOfAddressRange = u64;

pub const ADDRESS_SPACE_BITS: u8= 64;
pub const LEVELS: u8 = ADDRESS_SPACE_BITS.ilog(4) as u8;
pub const BLOCK_SIZE:u8 = (ADDRESS_SPACE_BITS-2).ilog2() as u8;
pub const BITS_OF_ADDRESS_PER_LEVEL: u8 = 2;
*/
pub trait InosculConfig {
    const ADDRESS_SPACE_SIZE_IN_BYTES: u16;
    const ADDRESS_SPACE_SIZE_IN_BITS: u16 = Self::ADDRESS_SPACE_SIZE_IN_BYTES * 8;
    // number of nodes tracked
    const NUMBER_OF_LAYERS: u16 = (Self::ADDRESS_SPACE_SIZE_IN_BITS / 2) - 1;
    const BRANCHING_FACTOR: u16 = 4;
}

pub struct InosculStats {
    pub address_space_size_in_bits: u16,
    pub address_space_size_in_bytes: u16,

    pub number_of_layers: u16,
    pub total_number_of_sub_buckets_handled: u16,
    pub total_number_of_reps_tracked: u16,

    pub sorted_address_pointer: u16,
    pub neighbor_link_range_idxs: u16,
    pub bytes_used_per_tracked_node: u16,

    pub number_of_reps_tracked_for_sub_bucket: u16,
    pub total_number_of_nodes_tracked: u16,
    pub total_bytes_used_tracking_nodes: u16,

    pub max_path_length: u16,
    pub max_links_tracked: u16,
    pub link_timestamp: u16, // rename this bytes_per_link_timestamp
    pub bytes_per_link: u16,
    pub total_bytes_used_tracking_links: u16,

    pub total_bytes_used: u16,
}
impl InosculStats {
    fn calc_mem_usage<T: InosculConfig>(
        max_path_length: u16,
        number_of_reps_tracked_for_sub_bucket: u16,
    ) -> InosculStats {
        // number of nodes tracked
        let number_of_layers = (T::ADDRESS_SPACE_SIZE_IN_BITS / 2) - 1; // minus 1 is becaue the lest layer does track repesintives for the subbuckes but the nodes thenself
        let branching_factor = 4;
        let total_number_of_sub_buckets_handled = number_of_layers * branching_factor;
        let total_number_of_reps_tracked =
            number_of_reps_tracked_for_sub_bucket * total_number_of_sub_buckets_handled;
        // bytes used to track nodes
        let sorted_address_pointer = 1;
        let neighbor_link_range_idxs = 2;
        let bytes_used_per_tracked_node =
            T::ADDRESS_SPACE_SIZE_IN_BYTES + sorted_address_pointer + neighbor_link_range_idxs;

        let total_number_of_nodes_tracked = total_number_of_reps_tracked + branching_factor;
        let total_bytes_used_tracking_nodes =
            bytes_used_per_tracked_node * total_number_of_nodes_tracked;

        // number of links tracked
        let max_links_tracked = max_path_length * total_number_of_nodes_tracked;
        // bytes use to track
        let link_timestamp = 2; // 10 minute uses since epoch rebase them every year andset ones the fel behind the epoch to the epoch
        let bytes_per_link = T::ADDRESS_SPACE_SIZE_IN_BYTES + link_timestamp; // forwarder a stored athe high end of the link cache memory pool.
        let total_bytes_used_tracking_links = bytes_per_link * max_links_tracked;

        let total_bytes_used = total_bytes_used_tracking_nodes + total_bytes_used_tracking_links;
        println!("upper bound on memory use is {} kbytes\nTotal bytes per node tracked {bytes_used_per_tracked_node}\ntotal bytes per link tracked {bytes_per_link}", total_bytes_used as f32 / 1024.0);

        InosculStats {
            address_space_size_in_bits: T::ADDRESS_SPACE_SIZE_IN_BITS,
            address_space_size_in_bytes: T::ADDRESS_SPACE_SIZE_IN_BYTES,
            number_of_layers,
            total_number_of_sub_buckets_handled,
            number_of_reps_tracked_for_sub_bucket,
            total_number_of_reps_tracked,
            sorted_address_pointer,
            neighbor_link_range_idxs,
            bytes_used_per_tracked_node,
            total_number_of_nodes_tracked,
            total_bytes_used_tracking_nodes,
            max_path_length,
            max_links_tracked,
            link_timestamp,
            bytes_per_link,
            total_bytes_used_tracking_links,
            total_bytes_used,
        }
    }
}
