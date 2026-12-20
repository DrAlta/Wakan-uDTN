/// Maximum number of sorted 64-bit hashes retained in an in-memory `FracMinHashId`.
/// Local sketches keep up to 16 hashes for high-accuracy `CliqueState` unions and
/// containment estimates, while wire truncation packs the smallest 4 (or 2) hashes.
pub const MAX_SKETCH_LEN: usize = 16;

/// Deterministically hashes a 64-bit node identifier into uniform 64-bit space
/// using a SplitMix64 finalizer.
#[inline]
pub fn hash_node(id: u64) -> u64 {
    let mut z = id.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Adaptive-scale FracMinHash sketch representing a `Conflu` gathering or `Clique` community.
///
/// Stores up to `MAX_SKETCH_LEN` smallest unique 64-bit node hashes in ascending order.
/// When `len < capacity`, the effective sampling scale is `1.0` (exact set representation).
/// When `len == capacity`, the effective scale is `max_hash / 2^64`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FracMinHashId {
    /// Sorted, deduplicated smallest 64-bit hashes.
    pub(crate) hashes: Vec<u64>,
    /// Maximum number of hashes retained (`MAX_SKETCH_LEN` by default).
    pub(crate) capacity: usize,
}

impl FracMinHashId {
    /// Creates an empty sketch with default `MAX_SKETCH_LEN` capacity.
    pub fn empty() -> Self {
        Self {
            hashes: Vec::new(),
            capacity: MAX_SKETCH_LEN,
        }
    }

    /// Builds an adaptive FracMinHash sketch from an iterator of `NodeId`s (`u64`).
    /// Returns `None` if the iterator yields no nodes.
    pub fn from_nodes<I>(nodes: I) -> Option<Self>
    where
        I: IntoIterator<Item = u64>,
    {
        Self::from_nodes_with_cap(nodes, MAX_SKETCH_LEN)
    }

    /// Builds a sketch with a custom maximum hash retention capacity.
    pub fn from_nodes_with_cap<I>(nodes: I, capacity: usize) -> Option<Self>
    where
        I: IntoIterator<Item = u64>,
    {
        let cap = capacity.max(1);
        let mut hashes: Vec<u64> = nodes.into_iter().map(hash_node).collect();
        if hashes.is_empty() {
            return None;
        }
        hashes.sort_unstable();
        hashes.dedup();
        hashes.truncate(cap);

        Some(Self {
            hashes,
            capacity: cap,
        })
    }

    /// Number of retained hashes in this sketch.
    #[inline]
    pub fn len(&self) -> usize {
        self.hashes.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.hashes.is_empty()
    }

    /// Returns the sorted slice of retained 64-bit hashes.
    #[inline]
    pub fn hashes(&self) -> &[u64] {
        &self.hashes
    }

    /// Effective FracMinHash sampling fraction $s \in (0.0, 1.0]$.
    ///
    /// If the sketch has not saturated `capacity`, every node in the set is captured ($s = 1.0$).
    /// Otherwise, $s = h_{\max} / 2^{64}$.
    pub fn effective_scale(&self) -> f64 {
        if self.hashes.is_empty() || self.hashes.len() < self.capacity {
            1.0
        } else {
            let max_h = *self.hashes.last().unwrap();
            ((max_h as f64) / (u64::MAX as f64)).clamp(1e-12, 1.0)
        }
    }

    /// Estimates the true cardinality $|S| = |\text{FMH}_s(S)| / s$ of the underlying set.
    pub fn estimated_cardinality(&self) -> f64 {
        if self.hashes.is_empty() {
            return 0.0;
        }
        (self.hashes.len() as f64) / self.effective_scale()
    }

    /// Merges another sketch into `self` via set union, retaining the smallest `self.capacity`
    /// hashes (preserving the unbiased FracMinHash invariant).
    pub fn merge_union(&mut self, other: &Self) {
        if other.hashes.is_empty() {
            return;
        }
        self.hashes.extend_from_slice(&other.hashes);
        self.hashes.sort_unstable();
        self.hashes.dedup();
        self.hashes.truncate(self.capacity);
    }

    /// Tests whether `node_id` is present in this sketch (when its hash falls within `self`'s
    /// scale window), returning:
    /// - `Some(true)` if `node_id` is definitively in the sketch,
    /// - `Some(false)` if `node_id`'s hash is $\le h_{\max}$ (in-window) but absent,
    /// - `None` if `node_id`'s hash exceeds the sketch's subsampled window ($h > h_{\max}$).
    pub fn contains_node(&self, node_id: u64) -> Option<bool> {
        if self.hashes.is_empty() {
            return Some(false);
        }
        let h = hash_node(node_id);
        if self.hashes.binary_search(&h).is_ok() {
            return Some(true);
        }
        if self.hashes.len() < self.capacity {
            // Exact set (s == 1.0): absence from hashes guarantees absence from set
            Some(false)
        } else {
            let max_h = *self.hashes.last().unwrap();
            if h <= max_h {
                Some(false)
            } else {
                None
            }
        }
    }

    /// Returns the scale-aligned intersection count and denominator $|A'|$ at the shared
    /// minimum scale $s_{\text{common}} = \min(s_A, s_B)$.
    fn common_scale_intersection(&self, other: &Self) -> (usize, usize) {
        if self.hashes.is_empty() || other.hashes.is_empty() {
            return (0, 0);
        }

        // Determine the tighter upper hash bound when either sketch is subsampled
        let bound_a = if self.hashes.len() >= self.capacity {
            *self.hashes.last().unwrap()
        } else {
            u64::MAX
        };
        let bound_b = if other.hashes.len() >= other.capacity {
            *other.hashes.last().unwrap()
        } else {
            u64::MAX
        };
        let common_bound = bound_a.min(bound_b);

        let sub_a: Vec<u64> = self
            .hashes
            .iter()
            .copied()
            .filter(|&h| h <= common_bound)
            .collect();
        let sub_b: Vec<u64> = other
            .hashes
            .iter()
            .copied()
            .filter(|&h| h <= common_bound)
            .collect();

        if sub_a.is_empty() {
            return (0, 0);
        }

        let mut i = 0;
        let mut j = 0;
        let mut inter = 0;
        while i < sub_a.len() && j < sub_b.len() {
            match sub_a[i].cmp(&sub_b[j]) {
                std::cmp::Ordering::Less => i += 1,
                std::cmp::Ordering::Greater => j += 1,
                std::cmp::Ordering::Equal => {
                    inter += 1;
                    i += 1;
                    j += 1;
                }
            }
        }

        (inter, sub_a.len())
    }

    /// Unbiased FracMinHash containment $\hat{C}(\text{self} \subseteq \text{other}) \in [0.0, 1.0]$:
    /// estimates $|A \cap B| / |A|$ even when $|B| \gg |A|$.
    pub fn containment(&self, other: &Self) -> f64 {
        let (inter, denom_a) = self.common_scale_intersection(other);
        if denom_a == 0 {
            return 0.0;
        }
        ((inter as f64) / (denom_a as f64)).clamp(0.0, 1.0)
    }

    /// Symmetric max-containment $\max(\hat{C}(A \subseteq B), \hat{C}(B \subseteq A)) \in [0.0, 1.0]$.
    /// Useful for snapping sub-cluster observations onto canonical graph vertices.
    pub fn symmetric_containment(&self, other: &Self) -> f64 {
        self.containment(other).max(other.containment(self))
    }

    /// Estimates the actual number of shared members $|A \cap B|$ between `self` and `other`.
    pub fn expected_intersection_size(&self, other: &Self) -> f64 {
        let (inter, _) = self.common_scale_intersection(other);
        let common_scale = self.effective_scale().min(other.effective_scale());
        (inter as f64) / common_scale
    }
}
