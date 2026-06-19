#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd)]
pub enum NeighborPhase {
    Idle,
    HelloExchanged,
    RibDictSent,
    RibSent,
    OffersExchanged,
}
