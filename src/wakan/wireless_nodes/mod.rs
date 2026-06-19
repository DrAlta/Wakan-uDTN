//!
//! * every node is a parent
//! ** is is parent tree with grandchildren that are with a lower id than itself
mod beepy_node;
pub use beepy_node::{BeepyConfig, BeepyNode, BeepyPacket};
mod inosculated_tree_node;
pub use inosculated_tree_node::{InosculatedTreeNode, InosculatedTreePacket};
mod flood_node;
pub use flood_node::{FloodConfig, FloodNode, FloodPacket};
mod local_minimum_cluster_node;
pub use local_minimum_cluster_node::{
    LocalMinimumClusterConfig, LocalMinimumClusterNode, LocalMinimumClusterPacket,
};
mod lahar_node;
pub use lahar_node::{LaharNode, LaharPacket};
pub mod scoms_tree_node1;
pub mod scoms_tree_node2;
mod virtual_vote_node;
pub use virtual_vote_node::{VirtualVoteNode, VirtualVotePacket};
mod wakan_node;
pub use wakan_node::{WakanNode, WakanPacket};
mod zillions_of_trees_node;
pub use zillions_of_trees_node::{ZillionsOfTreesNode, ZillionsOfTreesPacket};
