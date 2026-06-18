use std::collections::BTreeMap;

use crate::wakan::modules::approach::ApproachHop;
use crate::wakan_sim::Time;
use crate::Set;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ApproachPath<NodeAddress>(pub BTreeMap<Time, Set<ApproachHop<NodeAddress>>>);
impl<NodeAddress: Clone> ApproachPath<NodeAddress> {
    pub fn copy_with_meeting_after_time_removed(&self, time: Time) -> Self {
        let mut new_map = BTreeMap::new();

        for (time2, hops) in self.0.iter().filter(|(t, _)| *t <= &time) {
            new_map.insert(time2.clone(), hops.clone());
        }

        ApproachPath(new_map)
    }
}
impl<NodeAddress: Clone + Ord> ApproachPath<NodeAddress> {
    pub fn append(&mut self, other: ApproachPath<NodeAddress>) {
        for (time, hops) in other.0 {
            self.0.entry(time).or_insert_with(Set::new).extend(hops);
        }
    }
    pub fn insert(&mut self, time: Time, approach_hop: ApproachHop<NodeAddress>) -> bool {
        self.0
            .entry(time)
            .or_insert_with(Set::new)
            .insert(approach_hop)
    }
}
