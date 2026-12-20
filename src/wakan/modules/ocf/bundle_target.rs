/// Destination specification for an OCF bundle (either a specific node or a pub/sub topic).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BundleTarget {
    Node(u64),
    Topic(u32),
}
