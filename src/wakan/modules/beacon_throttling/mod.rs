mod beacon_throttling;
pub use beacon_throttling::BeaconThrottling;
mod compute_time_of_next_beacon;
mod handle_beacon;
mod new;
mod ready_to_beat;
mod set_time_of_next_beacon;

//const HLU_SMOOTHING_NUMERATOR: u64 = 1;
const HLU_SMOOTHING_DENOMINATOR: u64 = 10;
