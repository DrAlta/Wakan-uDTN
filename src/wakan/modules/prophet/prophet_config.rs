use crate::wakan_sim::Time;

#[derive(Debug, Clone)]
pub struct ProphetConfig {
    pub seconds_in_time_unit: f64,
    pub beta: f64,
    pub gamma: f64,
    pub penc_max: f64,
    pub i_typ: f64,
    pub hello_interval: Time,
    pub rib_interval: Time,
}

impl Default for ProphetConfig {
    fn default() -> Self {
        Self {
            seconds_in_time_unit: 1.0,
            beta: 0.9,
            gamma: 0.999_885_791,
            penc_max: 0.5,
            i_typ: 1800.0,
            hello_interval: 10,
            rib_interval: 30,
        }
    }
}
