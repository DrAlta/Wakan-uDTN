//! Adaptive-scale FracMinHash set sketches and distance-adaptive wire truncation
//! (`8B`, `6B`, `4B`, `2B`) for topological `Conflu` and `Clique` identification.

mod sketch;
pub use sketch::{hash_node, FracMinHashId, MAX_FRESHNESS, MAX_SKETCH_LEN};
mod quantize;
pub use quantize::{PrecisionTier, TruncatedFmhId};

#[cfg(test)]
mod tests;
