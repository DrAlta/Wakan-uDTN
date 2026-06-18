use crate::wakan_sim::NodeId;

pub trait Parent {
    fn get_parent(&self) -> Option<NodeId>;
}
