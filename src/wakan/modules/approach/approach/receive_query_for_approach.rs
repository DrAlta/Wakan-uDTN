use crate::wakan::{Time, modules::approach::{Approach, ApproachPacket, ApproachPath}};

impl<NodeAddress: Clone + Ord> Approach<NodeAddress> {

    pub fn receive_query_for_approach(&self, with: NodeAddress, time: Time, path: &ApproachPath<NodeAddress>) -> Vec<ApproachPacket<NodeAddress>> {
        self.find_approach_for(with, time, path)
    }
}