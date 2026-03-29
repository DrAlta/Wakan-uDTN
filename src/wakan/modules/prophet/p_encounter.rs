use qol::AsA;

use crate::{Number, wakan::{Time, modules::prophet::ENCOUTER_MAX}};

pub fn p_encounter(intvl: Time, i_typ:Time)-> Number {
    if intvl > i_typ {
        ENCOUTER_MAX * (intvl / i_typ).as_a::<Number>()
    } else {
        ENCOUTER_MAX
    }
}
