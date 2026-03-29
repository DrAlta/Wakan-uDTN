use crate::wakan::{NodeId, Time};

use super::BundleId;

/// A minimal "bundle" for PRoPHET to route
#[derive(Debug, Clone)]
pub struct Bundle {
    pub id: BundleId,
    pub src: NodeId,
    pub dst: NodeId,
    pub created_at: Time,
}
