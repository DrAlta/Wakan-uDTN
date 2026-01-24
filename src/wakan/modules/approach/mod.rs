/*

come to think of it since it assumed that all the nodes on online at he same tiem 
it can just send the relevent meeting to some coordinator and just send the deadline to 
the nodes it's planning on meeting

----

note: I need to change this so that when an approach request is received the receiving node should add the meeting between it and the asking node 

not the asking node adding the meeting with the node it is asking for an approach from


thou that assumes information symmetry. thou we are passing the last meeting time before the

for best delivery rate we should integrate the meetings between asking node and questioned node that the asking node informed the questioned node about with their meeting that the question node knows about.

*/
mod approach;
pub use approach::Approach;
mod approach_hop;
pub use approach_hop::ApproachHop;
mod approach_packet;
pub use approach_packet::ApproachPacket;
mod approach_path;
pub use approach_path::ApproachPath;

