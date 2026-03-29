use crate::{Number, wakan::Time};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct MuleInfo {
    pub(super) p_old: Number,
    pub(super) last_contact: Time,
}