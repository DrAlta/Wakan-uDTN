mod sketch;
pub use sketch::{hash_node, FracMinHashId, MAX_SKETCH_LEN};
mod quantize;
pub use quantize::{PrecisionTier, TruncatedFmhId};

#[cfg(test)]
mod tests;
