use crate::wakan::Time;

mod handle_hop_limit_update_packet;
mod hop_limit_update;
pub use hop_limit_update::HopLimitUpdate;
mod ready_to_beat;
mod new;

pub const TARGET_INTERVAL: Time = 4 * 60 * 60 * 1000; // every 4 hours