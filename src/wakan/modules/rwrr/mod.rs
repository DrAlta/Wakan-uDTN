//! Rendezvous with Rama Routing (`RwRR`) — dual-radio delay-tolerant routing built on
//! adaptive [`FracMinHashId`](crate::wakan::modules::frac_min_hash::FracMinHashId) topology
//! clustering, `Rama Converge` coalition `Bundolphin` slicing, 3-phase `Spaghettification`
//! Pod transfers, and `Rama Depot` `ClaimStub` pulls.

mod coalition;
pub use coalition::{
    partition_rama_converge_coalition, CoalitionSlice, CustodyStore, IncomingPodReplica, LegMemory,
    OutgoingPod, CLAIM_STUB_BYTES,
};
mod config;
pub use config::RwrrConfig;
mod packets;
pub use packets::{
    BundleKind, Bundolphin, ConfluKey, PheromoneHop, PheromoneTrail, RwrrControlPacket,
    RwrrMulePacket, TrajectoryBid,
};
mod router;
pub use router::RwrrRouter;
mod topology;
pub use topology::{
    ConfluCapacityTable, ConfluGraph, ConfluSession, LeaveOutcome, MeetingCounts, SettleOutcome,
};

#[cfg(test)]
mod tests;
