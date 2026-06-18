use super::BundleId;
use crate::wakan_sim::{NodeId, Time};

/// A minimal "bundle" for PRoPHET to route
#[derive(Debug, Clone)]
pub struct Bundle {
    pub id: BundleId,
    pub src: NodeId,
    pub dst: NodeId,
    pub created_at: Time,
}
