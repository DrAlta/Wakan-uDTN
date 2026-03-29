use std::collections::BTreeMap;

use crate::{Welford, wakan::{Time, modules::prophet::MuleInfo}};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Prophet<NodeAddress> {
    pub(super) info_about_mules: BTreeMap<NodeAddress, MuleInfo>,
    pub(super) i_typ: Welford<Time>
}
