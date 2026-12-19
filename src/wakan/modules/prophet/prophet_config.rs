use crate::{
    wakan::modules::prophet::{ForwardingStrategy, QueuePolicy},
    wakan_sim::Time,
};
#[derive(Debug, Clone)]
pub struct ProphetConfig {
    pub seconds_in_time_unit: f64,
    pub beta: f64,
    pub gamma: f64,
    pub penc_max: f64,
    pub i_typ: f64,
    pub p_min: f64, // Minimum predictability threshold before pruning
    pub hello_interval: Time,
    pub link_timeout: Time,
    pub rib_interval: Time,
    pub default_ttl: Time,
    pub max_buffer_bundles: Option<usize>,
    pub forwarding_strategy: ForwardingStrategy,
    pub queue_policy: QueuePolicy,
    pub nf_max: u32,   // Max forwards for GTMX / GTMX+
    pub p_thresh: f64, // Minimum P(b,d) for GTHR
}
impl Default for ProphetConfig {
    fn default() -> Self {
        Self {
            seconds_in_time_unit: 1.0,
            beta: 0.9,
            gamma: 0.999_885_791,
            penc_max: 0.5,
            i_typ: 1800.0,
            p_min: 0.001,
            hello_interval: 10,
            link_timeout: 35,
            rib_interval: 30,
            default_ttl: 3600,
            max_buffer_bundles: Some(100),
            forwarding_strategy: ForwardingStrategy::default(),
            queue_policy: QueuePolicy::default(),
            nf_max: 10,
            p_thresh: 0.25,
        }
    }
}
