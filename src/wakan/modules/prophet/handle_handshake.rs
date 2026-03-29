use std::collections::BTreeMap;

use crate::{Number, wakan::modules::{Prophet, prophet::{BETA, MuleInfo}}};

impl<NodeAddress: Ord> Prophet<NodeAddress>{
    pub fn handle_handshake(&mut self, origin: NodeAddress, predictabilities: &BTreeMap<NodeAddress, Number>) {
        let origin_predictability = self.get_p_old(&origin);
        for (trans_mules_address, trans_mules_predictability) in predictabilities{
            if let Some(MuleInfo { p_old, .. }) = self.info_about_mules.get_mut(trans_mules_address){
                let delta = (Number::ONE - &*p_old) * origin_predictability * trans_mules_predictability * BETA;
                *p_old += delta;
            } else {
                todo!()
            };
        }
    }
}
