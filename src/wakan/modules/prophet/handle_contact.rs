use crate::{Number, wakan::{Time, modules::{Prophet, prophet::{DELTA, ENCOUTER_FIRST, FIRST_THRESHOLD, p_encounter, MuleInfo}}}};

impl<NodeAddress: Ord> Prophet<NodeAddress>{
    pub fn contact(&mut self, newcomer: NodeAddress, now: Time) {
        if let Some(MuleInfo { p_old, last_contact: last_met }) = self.info_about_mules.get_mut(&newcomer){
            

            let time_between_contact = now - &*last_met;
            *last_met = now;
            if *p_old  < FIRST_THRESHOLD {

            } else {
                let delta = (Number::ONE - DELTA - &*p_old) * p_encounter(time_between_contact, self.i_typ.mean());
                *p_old += delta;
            }
            self.i_typ.update(time_between_contact);
        } else {
            self.info_about_mules.insert(newcomer, MuleInfo { p_old: ENCOUTER_FIRST, last_contact: now });
        };
    }
}
