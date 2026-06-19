use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::wakan_sim::NodeId;

#[derive(Deserialize, Serialize, Debug)]
pub struct RawNode<C> {
    pub id: NodeId,
    pub x: f32,
    pub y: f32,
    pub outbound_links: BTreeSet<NodeId>,
    pub config: C,
}
/*
impl<P, N: WirelessNode<P,C>, C> From<Node<P, N, C>> for RawNode<C> {
    fn from(value: Node<P, N, C>) -> Self {
        RawNode<C> {
            id: value.id,
            x: value.x.into(),
            y: value.y.into(),
            outbound_links: value.outbound_links,
            config: value
        }
    }
}

impl<P, N: WirelessNode<P,C>, C> From<&Node<P, N,C>> for RawNode<C> {
    fn from(value: &Node<P, N, C>) -> Self {
        RawNode {
            id: value.id.clone(),
            x: value.x.into(),
            y: value.y.into(),
            outbound_links: value.outbound_links.clone(),
            config: value.c
        }
    }
}
    */
