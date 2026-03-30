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
mod find_next_path;
mod in_canopy;
mod new;

#[cfg(test)]
mod tests;