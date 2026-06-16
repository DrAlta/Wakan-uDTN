//! if we want to merge ranges then hop count to the merged range should be the 
//! largest; as we want to make sure the true distance is at least that amount
//!
//! 2026-06-15
//! if a link goes to a node with a lower id that myown and that node hase a link to a node with an lower id than his it'sa downward link
//! if a link goes to a node with a higher id that myown and that node hase a link to a node with an higher id than his it'sa upwards link
//! all links that aren't upwards links or downwards links are outward links. we create a spanning tree out of all the outwards links in the graph
//! when routing if the destination is lower then my id I flood it over down downwards links and the spanning tree links, if the destation has higher id then me then I flood it over upwards links and the spanning tree links
//! 
//! alternativel we flood to downward nighvors that have their own downward nighvor that is lower than the destinatio vis a vis with upward neighbors
//! 
//! 9-1-2-3
//! 
//! we need to report to are downward parents the highest of are diresnt nightbores or reported by dowward child vis a vis upward
mod structs;
pub use structs::{ZillionsOfTreesNode, ZillionsOfTreesPacket};

const MAX_AGE: u64 = 10;
