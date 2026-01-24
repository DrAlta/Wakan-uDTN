//! rename this `LaharRouting`  and call it "Laharing"
use crate::wakan::Time;

mod handle_hop_limit_update_packet;
mod hop_limit_update;
pub use hop_limit_update::HopLimitUpdate;
mod new;
mod ready_to_beat;

pub const TARGET_INTERVAL: Time = 4 * 60 * 60 * 1000; // every 4 hours
pub const MIN_BEACON_INTERVAL: Time = 4 * 60 * 60 * 1000; // every 4 hours
