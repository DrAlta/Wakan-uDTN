mod lahar_node;
pub use lahar_node::LaharNode;
mod lahar_packet;
pub use lahar_packet::LaharPacket;

#[cfg(test)]
mod tests;

pub type LaharConfig = ();
pub struct InosculatedTreeNode {}

pub enum InosculatedTreePacket {}
