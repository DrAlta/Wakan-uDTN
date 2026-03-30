use std::{array, collections::BTreeMap};

use qol::assert_specimen;

use crate::wakan::wireless_nodes::distributed_dict_node::{
    Block, Path,
};

use super::*;
    #[test]
    fn cano() {
        let path = Path::from_raw(vec![1, 2, 3, 4, 5]);
        let root = array::from_fn(|_| Block::default());
        let levels = array::from_fn(|_| array::from_fn(|_| (0u64, Block::default())));
        let distributed_dict = DistributedDict {
            root,
            levels,
            canopy: 0,
            tracked_nodes: BTreeMap::from([(42, path.clone())]),
            extended_blocks: Vec::new(),
        };
        let x = distributed_dict.find_next_path(42);
        assert_specimen!(x, Some(&path))
    }
    #[test]
    fn level_0() {
        let path = Path::from_raw(vec![1, 2, 3, 4, 5]);
        let root = array::from_fn(|_| Block::default());
        let mut levels = array::from_fn(|_| array::from_fn(|_| (0u64, Block::default())));
        levels[0][0].0 = 190;
        levels[0][0].1.add_owner(42);
        let distributed_dict = DistributedDict {
            root,
            levels,
            canopy: 64000,
            tracked_nodes: BTreeMap::from([(42, path.clone())]),
            extended_blocks: Vec::new(),
        };
        let x = distributed_dict.find_next_path(200);
        assert_specimen!(x, Some(&path))
    }
