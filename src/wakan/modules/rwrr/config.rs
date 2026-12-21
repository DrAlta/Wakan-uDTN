//! Configuration parameters for Rendezvous with Rama Routing (`RwRR`).
//!
//! Covers dual-radio scheduling (LoRa control plane vs. Wi-Fi `Rama Incident` data plane),
//! `Bundolphin` packet slicing, `Rama Depot` buffer thresholds, `FracMinHashId` topology
//! clustering, and SPT + Belief Propagation heuristic tuning.

use crate::wakan_sim::Time;

/// Protocol, radio timing, buffer, and routing parameters for [`super::RwrrRouter`].
#[derive(Debug, Clone)]
pub struct RwrrConfig {
    // --- Dual-Radio Interfaces ---
    /// Radio index for the long-range, low-bandwidth Control Plane (LoRa).
    pub lora_radio: usize,
    /// Radio index for the high-bandwidth, on-demand `Rama Incident` Data Plane (Wi-Fi).
    pub wifi_radio: usize,

    // --- Liveness & Arrival Wave Timing ---
    /// Interval between minimal keep-alive `"I'm still here"` heartbeats.
    pub heartbeat_interval: Time,
    /// Timeout before a silent neighbor is considered disconnected from the current `Conflu`.
    pub link_timeout: Time,

    // --- FracMinHash Topology Clustering & Drift ---
    /// Containment threshold in `(0.0, 1.0)` for `Conflu` departure and traveling-party splits.
    pub departure_threshold: f64,
    /// Symmetric containment threshold in `(0.0, 1.0)` for matching and re-keying `Conflu` IDs.
    pub match_threshold: f64,
    /// Fixed ticket budget for bounded `MeetingCounts` lottery decay.
    pub ticket_budget: u64,
    /// Maximum number of `Conflu` aggregate capacity records retained before evicting
    /// the `Conflu` with the lowest free buffer space.
    pub max_capacity_entries: usize,

    // --- Bundolphin Slicing & Rama Depot Buffer Management ---
    /// Maximum payload bytes carried inside a single atomic `Bundolphin` packet unit.
    pub bundolphin_max_bytes: usize,
    /// Maximum total payload bytes a node can hold in custody across all `Bundolphin`s.
    pub max_buffer_bytes: usize,
    /// Buffer utilization ratio (`0.0..=1.0`) above which a node enters `Rama Depot`
    /// load-shedding mode and offloads custody to lighter peers in its `Rama Drove`.
    pub depot_offload_ratio: f64,
    /// Minimum `Data` bundle byte size above which a `Rama Depot` retains the heavy payload
    /// locally and emits a lightweight `ClaimStub` toward likely destination `Conflu`s.
    pub depot_stub_threshold_bytes: usize,

    // --- Trajectory Auctions & Forged Rendezvous ---
    /// Minimum end-to-end delivery score required to forge a `Rama Incident` contact.
    pub forge_threshold: f64,
    /// Minimum score advantage required to hand off custody during gradient ascent.
    pub handoff_margin: f64,
    /// Duration an armed Wi-Fi rendezvous window stays open awaiting arrival at `handoff_conflu`.
    pub rendezvous_ttl: Time,
    /// Local TTL for remembering handed-off `(bundle_id, target_conflu)` legs to prevent
    /// ping-pong loops while allowing cul-de-sac bridge backtracking.
    pub leg_memory_ttl: Time,
    /// Default bundle time-to-live duration.
    pub default_ttl: Time,

    // --- SPT + Belief Propagation Heuristic ---
    /// Minimum destination-meeting likelihood required to keep a candidate target `Conflu`.
    pub min_target_likelihood: f64,
    /// Damping penalty in `(0.0, 1.0)` applied to secondary (non-SPT) belief propagation paths.
    pub non_spt_penalty: f64,
    /// Number of belief propagation sweeps across non-SPT edges.
    pub bp_iterations: usize,

    // --- Graph Evaporation ---
    /// Interval between periodic pheromone edge evaporation sweeps.
    pub evaporate_interval: Time,
    /// Multiplicative decay factor applied to `Conflu` transition edges on each sweep.
    pub graph_decay_factor: f64,
    /// Minimum edge likelihood retained in the `Conflu` graph after evaporation.
    pub min_edge_weight: f64,

    /// Minimum number of times a mule must have visited a `Conflu` before advertising it
    /// as a repeatable future stop in its cycle (default: `5`).
    pub min_cycle_visits: u8,
}

impl Default for RwrrConfig {
    fn default() -> Self {
        Self {
            lora_radio: 0,
            wifi_radio: 1,
            heartbeat_interval: 5,
            link_timeout: 20,
            departure_threshold: 0.15,
            match_threshold: 0.75,
            ticket_budget: 512,
            max_capacity_entries: 128,
            bundolphin_max_bytes: 1024,
            max_buffer_bytes: 256 * 1024,
            depot_offload_ratio: 0.75,
            depot_stub_threshold_bytes: 32 * 1024,
            forge_threshold: 0.10,
            handoff_margin: 1e-4,
            rendezvous_ttl: 15,
            leg_memory_ttl: 60,
            default_ttl: 3600,
            min_target_likelihood: 0.05,
            non_spt_penalty: 0.5,
            bp_iterations: 2,
            evaporate_interval: 60,
            graph_decay_factor: 0.9,
            min_edge_weight: 0.02,
            min_cycle_visits: 5,
        }
    }
}
