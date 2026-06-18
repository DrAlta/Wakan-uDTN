use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use crate::wakan::Time;
use crate::wakan_sim::{NodeId, Radio};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NeighborInfo {
    pub first_seen: BTreeMap<Radio, Time>,
    pub last_seen: BTreeMap<Radio, Time>,
    pub neighbors_of_neighbor: BTreeSet<NodeId>,
    //    pub neighbors_of_neighbor: BTreeMap<NodeId, NeighborsNeighborInfo>, // don't do this. instead have just keep the neibhor neivher d adn then keep a hashmap of  NeighborsNeighborInfo
    pub lowest_accessible_thru: NodeId,
    pub lowest_id_known: NodeId,
}
#[allow(dead_code)]
impl NeighborInfo {
    pub fn simple_new(
        first_seen: BTreeMap<Radio, Time>,
        lowest_accessible_thru: NodeId,
        lowest_id_known: NodeId,
    ) -> Self {
        Self {
            last_seen: first_seen.clone(),
            first_seen,
            neighbors_of_neighbor: BTreeSet::new(),
            lowest_id_known,
            lowest_accessible_thru,
        }
    }
    pub fn new(
        first_seen: BTreeMap<Radio, Time>,
        last_seen: BTreeMap<Radio, Time>,
        neighbors_of_neighbor: BTreeSet<NodeId>,
        lowest_accessible_thru: NodeId,
        lowest_id_known: NodeId,
    ) -> Self {
        Self {
            first_seen,
            last_seen,
            neighbors_of_neighbor,
            lowest_accessible_thru,
            lowest_id_known,
        }
    }
    pub fn find_oldest_time(&self) -> Option<Time> {
        Some(
            self.first_seen
                .iter()
                .min_by(|(_, a), (_, b)| a.cmp(b))?
                .1
                .clone(),
        )
    }
    pub fn find_oldest_radio_time(&self) -> Option<(&Radio, &Time)> {
        self.first_seen
            .iter()
            .min_by(|(ar, at), (br, bt)| match at.cmp(bt) {
                Ordering::Less => Ordering::Less,
                Ordering::Equal => ar.cmp(br),
                Ordering::Greater => Ordering::Greater,
            })
    }
}
