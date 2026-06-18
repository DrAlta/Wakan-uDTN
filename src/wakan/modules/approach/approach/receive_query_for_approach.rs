use crate::wakan::modules::approach::{Approach, ApproachPacket, ApproachPath};
use crate::wakan_sim::Time;

impl<NodeAddress: Clone + Ord> Approach<NodeAddress> {
    pub fn receive_query_for_approach(
        &self,
        with: NodeAddress,
        time: Time,
        path: &ApproachPath<NodeAddress>,
    ) -> Vec<ApproachPacket<NodeAddress>> {
        self.find_approach_for(with, time, path)
    }
}
