mod dist;
pub use dist::{Point2D, ToroidalDist2D, MAX_TOROIDAL_SD, MIN_SD};
mod quantize;
pub use quantize::{PrecisionTier, TruncatedDistId};

#[cfg(test)]
mod tests;
