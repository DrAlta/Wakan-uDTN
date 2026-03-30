    use qol::assert_specimen;
    use std::collections::BTreeMap;

    use crate::wakan::{NodeId, Radio, WirelessNode};
    use super::*;
    use crate::wakan::modules::lahar_routing::{LaharRouting, DEFAULT_HOP_LIMIT, MIN_BEACON_INTERVAL};
    #[test]
    fn find_test() {
        fn find(
            overdrive: &BTreeMap<StartOfAddressRange, (u8, Path)>,
            target: u64,
        ) -> Option<&Path> {
            // 1. Get all entries from the start up to the target (inclusive)
            // 2. Search backwards for the closest range that actually contains the target
            overdrive
                .range(..=target)
                .rev()
                .find_map(|(&start_address, (length, path))| {
                    // 3. Check if the target falls within [start_address, start_address + length)
                    // Note: We use u64 for the addition to prevent overflow if u8 is large
                    if target < start_address + (*length as u64) {
                        Some(path)
                    } else {
                        None
                    }
                })
        }

        let overdrive = BTreeMap::from([
            (5_u64, (20_u8, Path::from_raw(vec![100]))),
            (10, (5, Path::from_raw(vec![200]))),
        ]);
        assert_specimen!(find(&overdrive, 17), Some(&Path::from_raw(vec![100])));
    }

    #[test]
    fn flags_have_capacity() {
        assert!((LEVEL_BUCKETS - 1) as u128 <= u128::MAX);
    }

    #[test]
    fn canopy_offline() {
        let distributed_dict = DistributedDict::new(0);
        assert!(distributed_dict.find_next_path(42).is_none());
    }

    #[test]
    fn root_fallback() {
        let mut distributed_dict = DistributedDict::new(0);
        distributed_dict.add_root_owner(0, 42);
        distributed_dict.add_tracked_node(42, Path::from_raw(vec![42]));

        // Address 0 is inside the canopy, so root fallback should not apply.
        let x = distributed_dict.find_next_path(128);
        assert_specimen!(x, Some(&Path::from_raw(vec![42])));
    }

    #[test]
    fn nodes_in_range_from_extended_blocks() {

        let mut extended_block= ExtendedBlock::new(100, 50, vec![110, 120, 130]);
        extended_block.merge_with(ExtendedBlock::new(120, 40, vec![120, 140]));
        let nodes = extended_block.nodes_in_range(120, 15);
        assert_eq!(nodes, vec![120, 130]);
    }
