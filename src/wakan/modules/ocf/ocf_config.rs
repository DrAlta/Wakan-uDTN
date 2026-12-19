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
    /// Minimum expected clique subscribers along a peer's LoRa pheromone trail
    /// to proactively forge a Wi-Fi contact for a topic bundle.
    pub min_expected_clique_members: f64,
    /// Interval between periodic `ConfluGraph` pheromone evaporation sweeps.
    pub evaporate_interval: Time,
    /// Multiplicative decay factor applied to `ConfluGraph` edges each sweep.
    pub graph_decay_factor: f64,
    /// Minimum edge likelihood retained in `ConfluGraph` after evaporation.
    pub min_edge_weight: f64,
}

impl Default for OcfConfig {
    fn default() -> Self {
        Self {
            lora_radio: 0,
            wifi_radio: 1,
            beacon_interval: 5,
            link_timeout: 20,
            departure_threshold: 0.15,
            match_threshold: 0.75,
            ticket_budget: 512,
            forge_threshold: 0.10,
            rendezvous_ttl: 15,
            default_ttl: 3600,
            routing: RoutingConfig::default(),
            min_expected_clique_members: 0.15,
            evaporate_interval: 60,
            graph_decay_factor: 0.9,
            min_edge_weight: 0.02,
        }
    }
}
