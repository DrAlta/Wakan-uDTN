use std::hash::Hash;
use crate::wakan::modules::frac_min_hash::PrecisionTier;

/// Wire-quantized, hashable Conflu key used in `ConfluGraph`, `MeetingCounts`,
/// `PheromoneHop`, and `OcfBundle::visited_custodians`.
pub trait TruncatedConfluKey: Copy + Eq + Hash + std::fmt::Debug {
    /// Full-precision sketch type this key rehydrates into.
    type Full: ConfluSketch<Truncated = Self>;

    /// Precision tier of this quantized key.
    fn tier(&self) -> PrecisionTier;

    /// Down-truncates this key to a coarser precision tier for multi-hop Conflu trails.
    fn truncate_to(&self, tier: PrecisionTier) -> Self;

    /// Rehydrates this quantized key back into a full sketch for membership/cardinality queries.
    fn rehydrate(&self) -> Self::Full;

    /// Asymmetric containment $\hat{C}(\text{self} \subseteq \text{other}) \in [0.0, 1.0]$.
    fn containment(&self, other: &Self) -> f64;

    /// Symmetric similarity / overlap $\in [0.0, 1.0]$ for snapping keys onto graph vertices.
    fn symmetric_containment(&self, other: &Self) -> f64;
}

/// Full-precision neighborhood/community sketch backing `ConfluSession` and `CliqueState`.
pub trait ConfluSketch: Clone + PartialEq + std::fmt::Debug {
    /// Associated wire-quantized key type (e.g., `TruncatedFmhId` or `TruncatedDistId`).
    type Truncated: TruncatedConfluKey<Full = Self>;

    /// Constructs a sketch from an iterator of 64-bit node IDs (returns `None` if empty).
    fn from_nodes<I: IntoIterator<Item = u64>>(nodes: I) -> Option<Self>;

    /// Returns `true` if the sketch contains no elements.
    fn is_empty(&self) -> bool;

    /// Estimated number of unique nodes represented by this sketch.
    fn estimated_cardinality(&self) -> f64;

    /// Merges `other` into `self` in place (set union or bounding-region merge).
    fn merge_union(&mut self, other: &Self);

    /// Asymmetric containment $\hat{C}(\text{self} \subseteq \text{other}) \in [0.0, 1.0]$.
    fn containment(&self, other: &Self) -> f64;

    /// Point membership test: `Some(true)` = definitely present, `Some(false)` = definitely absent,
    /// `None` = probabilistic / indeterminate.
    fn contains_node(&self, node_id: u64) -> Option<bool>;

    /// Quantizes this sketch into its wire-compact `Truncated` representation at `tier`.
    fn truncate(&self, tier: PrecisionTier) -> Self::Truncated;
}
