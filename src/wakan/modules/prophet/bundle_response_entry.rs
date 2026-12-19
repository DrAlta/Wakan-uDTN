use crate::wakan::modules::prophet::BundleId;

#[derive(Debug, Clone)]
pub struct BundleResponseEntry {
    pub bundle_id: BundleId,
    pub accepted: bool,
}
