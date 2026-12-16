use std::{array, collections::BTreeMap};

use qol::assert_specimen;

use crate::wakan::wireless_nodes::inoscul_node::{
    Block, Path,
};

use super::*;
    #[test]
    fn cano() {
        let path = Path::from_raw(vec![1, 2, 3, 4, 5]);
        let levels = array::from_fn(|_| array::from_fn(|_| Block::default()));
        let distributed_dict = DistributedDict {
            levels,
            extended_blocks: Vec::new(),
            my_address: 0,
        };
        let tracked_nodes = BTreeMap::from([(42, path.clone())]);
        let x = distributed_dict.find_next_path(42, &tracked_nodes);
        assert_specimen!(x, Some(&path))
    }
    #[test]
    fn level_0() {
        let path = Path::from_raw(vec![1, 2, 3, 4, 5]);
        let mut levels = array::from_fn(|_| array::from_fn(|_| Block::default()));
        levels[0][0].add_owner(42);
        let distributed_dict = DistributedDict {
            levels,
            my_address: u64::MAX,
            extended_blocks: Vec::new(),
        };
        let tracked_nodes = BTreeMap::from([(42, path.clone())]);

        let x = distributed_dict.find_next_path(200, &tracked_nodes);
        assert_specimen!(x, Some(&path))
    }
    #[test]
    fn canopy_offline() {
        let distributed_dict = DistributedDict::new(0);
        let tracked_nodes = BTreeMap::new();

        assert!(distributed_dict.find_next_path(42, &tracked_nodes).is_none());
    }
