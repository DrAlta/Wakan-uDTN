use super::BundleId;
use crate::wakan_sim::{NodeId, Time};

/// A minimal "bundle" for PRoPHET to route
#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub struct Bundle {
    pub id: BundleId,
    pub src: NodeId,
    pub dst: NodeId,
    pub created_at: Time,
    pub ttl: Time,
    pub size_bytes: usize,
    pub forward_count: u32, // NF in RFC 6693
    pub p_max: f64,         // Highest P(b,d) seen so far (for GRTR+/GTMX+)
    pub fp: f64,            // Cumulative favorability (for MOPR/Linear MOPR)
}
