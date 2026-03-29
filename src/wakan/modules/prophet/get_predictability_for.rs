use crate::{Number, wakan::modules::{Prophet, prophet::{ENCOUTER_FIRST, GAMMA, MuleInfo}}};

impl<NodeAddress: Ord> Prophet<NodeAddress>{
    pub fn get_predictability(&self, mule: &NodeAddress) -> Number {
        let Some(MuleInfo { p_old, last_contact }) = self.info_about_mules.get(mule) else {
            return ENCOUTER_FIRST;
        };
        let k: Number = ((last_contact * 3) / self.i_typ.mean()).into();

        p_old * GAMMA * k 
    }
}
