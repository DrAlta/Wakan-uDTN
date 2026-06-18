use crate::wakan::wireless_nodes::LocalMinimumClusterNode;
use crate::wakan_sim::Cluster;

impl Cluster<u64> for LocalMinimumClusterNode {
    fn get_cluster_id(&self) -> Option<u64> {
        todo!()
    }
}
