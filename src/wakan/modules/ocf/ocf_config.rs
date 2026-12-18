use crate::wakan::modules::toroidal_dist_id::RoutingConfig;
use crate::wakan_sim::Time;

#[derive(Debug, Clone)]
pub struct OcfConfig {
    /// Radio index for the long-range, low-bandwidth control plane (LoRa).
    pub lora_radio: usize,
    /// Radio index for the high-bandwidth, on-demand data plane (Wi-Fi).
    pub wifi_radio: usize,
    /// Interval between LoRa discovery & pheromone beacons.
    pub beacon_interval: Time,
    /// Timeout before a silent LoRa/Wi-Fi neighbor is considered disconnected.
    pub link_timeout: Time,
    /// Minimum newbies required before enforcing an arrival settlement timeout.
    pub min_newbies_for_timeout: usize,
    /// Likelihood threshold for Conflu departure & traveling-party splits.
    pub departure_threshold: f64,
    /// Similarity threshold for snapping rehydrated ConfluIds to existing graph nodes.
    pub match_threshold: f64,
    /// Fixed ticket budget for `MeetingCounts` lottery decay.
    pub ticket_budget: u64,
    /// Minimum cooperative bid score required to forge a Wi-Fi contact.
    pub forge_threshold: f64,
    /// How long a forged Wi-Fi rendezvous window stays open awaiting transfer.
    pub rendezvous_ttl: Time,
    /// Default bundle TTL.
    pub default_ttl: Time,
    /// SPT + Belief Propagation routing parameters.
    pub routing: RoutingConfig,
}

impl Default for OcfConfig {
    fn default() -> Self {
        Self {
            lora_radio: 0,
            wifi_radio: 1,
            beacon_interval: 5,
            link_timeout: 20,
            min_newbies_for_timeout: 3,
            departure_threshold: 0.15,
            match_threshold: 0.75,
            ticket_budget: 512,
            forge_threshold: 0.10,
            rendezvous_ttl: 15,
            default_ttl: 3600,
            routing: RoutingConfig::default(),
        }
    }
}
