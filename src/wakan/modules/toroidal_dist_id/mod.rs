//! # Toroidal Distribution ID (`toroidal-dist-id`)
//!
//! A zero-config mathematical foundation for **Opportunistic Contact Forging (OCF)**
//! and **Conflu / Clique** routing in delay-tolerant networks.
//!
//! ## Core Concepts
//! - **Repeating 2D Plane ($T^2$):** Nodes map deterministically onto a flat 2D unit
//!   torus $[0, 1) \times [0, 1)$ with wrap-around boundaries, eliminating center-pull
//!   and edge artifacts.
//! - **Re-Centered Euclidean Statistics:** Once the circular center $(\mu_x, \mu_y)$
//!   is computed on each periodic axis, the unit tile is re-centered on that mean so
//!   standard deviation $(\sigma_x, \sigma_y)$ uses ordinary flat 2D Euclidean math.
//! - **Unified Distribution ID (`ToroidalDist2D`):** Represents both topological
//!   meeting spots (`ConfluId`) and pub/sub subscriber communities (`CliqueId`).
//! - **Hierarchical Nybble Truncation:** Compresses 64-bit IDs (`4 × 16` bits) down
//!   to 48, 32, and 16 bits as hop distance increases, rehydrating to bin midpoints.

mod dist;
mod quantize;
mod session;
pub mod traveling_party;

pub use dist::{Point2D, ToroidalDist2D, MAX_TOROIDAL_SD, MIN_SD};
pub use quantize::{PrecisionTier, TruncatedDistId};
pub use session::{CliqueState, ConfluSession, LeaveOutcome};
#[cfg(test)]
mod tests;