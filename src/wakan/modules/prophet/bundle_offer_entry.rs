use crate::{
    wakan::modules::prophet::BundleId,
    wakan_sim::{NodeId, Time},
};

#[derive(Debug, Clone)]
pub struct BundleOfferEntry {
    pub bundle_id: BundleId,
    pub src: NodeId,
    pub dst: NodeId,
    pub created_at: Time,
    pub custody_requested: bool,
}
