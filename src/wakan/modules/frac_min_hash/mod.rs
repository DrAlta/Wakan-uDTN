//! Adaptive-scale FracMinHash set sketches and distance-adaptive wire truncation
//! (`8B`, `6B`, `4B`, `2B`) for topological `Conflu` and `Clique` identification.

mod sketch;
pub use sketch::{hash_node, FracMinHashId, MAX_FRESHNESS, MAX_SKETCH_LEN};
mod quantize;
pub use quantize::TruncatedFmhId;

#[cfg(feature = "conflu")]
use crate::wakan::modules::conflu::{ConfluSketch, PrecisionTier, TruncatedConfluKey};

#[cfg(feature = "conflu")]
impl TruncatedConfluKey for TruncatedFmhId {
    type Full = FracMinHashId;

    fn empty(tier: PrecisionTier) -> Self {
        Self {
            tier,
            len: 0,
            slots: [0; 4],
        }
    }

    fn tier(&self) -> PrecisionTier {
        self.tier
    }

    fn truncate_to(&self, tier: PrecisionTier) -> Self {
        TruncatedFmhId::truncate_to(self, tier)
    }

    fn rehydrate(&self) -> Self::Full {
        TruncatedFmhId::rehydrate(self)
    }

    fn containment(&self, other: &Self) -> f64 {
        TruncatedFmhId::containment(self, other)
    }

    fn symmetric_containment(&self, other: &Self) -> f64 {
        TruncatedFmhId::symmetric_containment(self, other)
    }
}

#[cfg(feature = "conflu")]
impl ConfluSketch for FracMinHashId {
    type Truncated = TruncatedFmhId;

    fn from_nodes<I: IntoIterator<Item = u64>>(nodes: I) -> Option<Self> {
        FracMinHashId::from_nodes(nodes)
    }
    fn is_empty(&self) -> bool {
        FracMinHashId::is_empty(self)
    }
    fn estimated_cardinality(&self) -> f64 {
        FracMinHashId::estimated_cardinality(self)
    }
    fn merge_union(&mut self, other: &Self) {
        FracMinHashId::merge_union(self, other)
    }
    fn containment(&self, other: &Self) -> f64 {
        FracMinHashId::containment(self, other)
    }
    fn contains_node(&self, node_id: u64) -> Option<bool> {
        FracMinHashId::contains_node(self, node_id)
    }
    fn truncate(&self, tier: PrecisionTier) -> Self::Truncated {
        TruncatedFmhId::from_sketch(self, tier)
    }
}

#[cfg(test)]
mod tests;
