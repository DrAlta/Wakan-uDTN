pub(crate) mod dist;
mod pheromone;
mod quantize;
mod routing;
mod session;

pub use dist::{Point2D, ToroidalDist2D, MAX_TOROIDAL_SD, MIN_SD};
pub use pheromone::{
    ConfluGraph, ConfluKey, LotteryRng, MeetingCounts, PheromoneHop, PheromoneTrail,
};
pub use quantize::{PrecisionTier, TruncatedDistId};
pub use routing::{CarrierBid, RoutingConfig, RoutingTarget};
pub use session::{CliqueState, ConfluSession, LeaveOutcome, SettleOutcome};

#[cfg(test)]
mod tests;
