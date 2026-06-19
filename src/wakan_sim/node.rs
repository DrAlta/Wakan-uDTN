use crate::wakan_sim::{NodeId, WirelessNode};
use ordered_f32::OrderedF32;
use std::{collections::BTreeSet, marker::PhantomData};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Node<P, N: WirelessNode<P, C>, C> {
    pub pd: PhantomData<C>,
    pub id: NodeId,
    pub wireless_node: N,
    pub x: OrderedF32,
    pub y: OrderedF32,
    pub outbound_links: BTreeSet<NodeId>,
    pub inbound_links: BTreeSet<NodeId>,

    pub phantom: PhantomData<P>,
}
impl<P, N: WirelessNode<P, C>, C> Node<P, N, C> {
    pub fn new(
        id: NodeId,
        x: f32,
        y: f32,
        outbound_links: BTreeSet<NodeId>,
        inbound_links: BTreeSet<NodeId>,
        config: C,
    ) -> Self {
        let wireless_node = WirelessNode::new(id.clone(), config);
        Node {
            pd: Default::default(),
            id,
            wireless_node,
            x: x.into(),
            y: y.into(),
            outbound_links,
            inbound_links,
            phantom: PhantomData,
        }
    }
}
