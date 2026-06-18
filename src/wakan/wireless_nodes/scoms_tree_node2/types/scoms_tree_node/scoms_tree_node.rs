use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    hash::Hash,
};

use super::super::NeighborInfo;
use crate::wakan::Time;
use crate::wakan_sim::NodeId;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScomsTreeNode {
    pub(in super::super::super) id: NodeId,
    pub(in super::super::super) next_beacon: Time,
    pub(in super::super::super) neighbors: BTreeMap<NodeId, NeighborInfo>,
    pub(in super::super::super) parent_maybe: Option<NodeId>,
    pub(in super::super::super) children: BTreeSet<NodeId>,
    pub(in super::super::super) lowest_known_node_id: NodeId,
    pub(in super::super::super) lowest_known_dirty: bool, // `lowest_known_dirty` is part of the delay to give time for the lowest id in tree mergers to travel along the tree
    pub(in super::super::super) send_packet_count: u64,
}

impl ScomsTreeNode {
    pub fn find_lowest_id_known_by_neighbor(&self) -> Option<(NodeId, NodeId)> {
        let x = self
            .neighbors
            .iter()
            .map(|(neighbor_id, neighbor_info)| {
                (
                    neighbor_id,
                    &neighbor_info.lowest_id_known,
                    neighbor_info.find_oldest_time(),
                )
            })
            .min_by(
                |(_, a_lowest, a_age), (_, b_lowest, b_age)| match a_lowest.cmp(b_lowest) {
                    Ordering::Less => Ordering::Less,
                    Ordering::Equal => a_age.cmp(b_age),
                    Ordering::Greater => Ordering::Greater,
                },
            )?;

        Some((x.0.clone(), x.1.clone()))
    }
    pub fn find_oldest_neighbor_that_the_lowest_id_can_be_accessed_thru(&self) -> Option<NodeId> {
        let x = self
            .neighbors
            .iter()
            .filter_map(|(neighbor_id, neighbor_info)| {
                Some((
                    neighbor_id,
                    &neighbor_info.lowest_accessible_thru,
                    neighbor_info.find_oldest_time()?,
                ))
            })
            .min_by(
                |(_, a_lowest, a_age), (_, b_lowest, b_age)| match a_lowest.cmp(b_lowest) {
                    Ordering::Less => Ordering::Less,
                    Ordering::Equal => a_age.cmp(b_age),
                    Ordering::Greater => Ordering::Greater,
                },
            )?;

        if x.0 .0 < self.id.0 {
            Some(x.0.clone())
        } else {
            None
        }
    }
    pub fn find_oldest_neighbor(&self) -> Option<&NodeId> {
        let x = self
            .neighbors
            .iter()
            .filter_map(|(neighbor_id, neighbor_info)| {
                Some((neighbor_id, neighbor_info.find_oldest_time()?))
            })
            .min_by(|(_, a), (_, b)| a.cmp(b))?;
        Some(x.0)
    }
}
