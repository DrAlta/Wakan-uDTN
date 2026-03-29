use crate::{Number, wakan::modules::{Prophet, prophet::{ENCOUTER_FIRST, MuleInfo}}};

impl<NodeAddress: Ord> Prophet<NodeAddress>{
    pub fn get_p_old(&self, mule: &NodeAddress) -> Number {
        let Some(MuleInfo { p_old, .. }) = self.info_about_mules.get(mule) else {
            return ENCOUTER_FIRST;
        };
        p_old.clone()
    }
}
