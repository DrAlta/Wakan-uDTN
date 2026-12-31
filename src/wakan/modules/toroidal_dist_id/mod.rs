mod dist;
pub use dist::{Point2D, ToroidalDist2D, MAX_TOROIDAL_SD, MIN_SD};
mod quantize;
pub use quantize::{PrecisionTier, TruncatedDistId};

#[cfg(feature = "conflu")]
use crate::wakan::modules::conflu::{ConfluSketch, TruncatedConfluKey};

#[cfg(feature = "conflu")]
impl ConfluSketch for ToroidalDist2D {
    type Truncated = TruncatedDistId;

    fn from_nodes<I: IntoIterator<Item = u64>>(nodes: I) -> Option<Self> {
        let pts: Vec<Point2D> = nodes.into_iter().map(Point2D::from_u64).collect();
        ToroidalDist2D::from_points(&pts, None)
    }
    // ... delegate merge_union, containment, contains_node(Point2D::from_u64(id)), truncate
}


#[cfg(test)]
mod tests;
