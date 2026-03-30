use super::*;


    #[test]
    fn lahar_routing_new_defaults() {
        let lahar = LaharRouting::new();
        assert_eq!(lahar.hop_limit(), DEFAULT_HOP_LIMIT);
        assert!(!lahar.ready_to_beat(0));
        assert!(lahar.ready_to_beat(MIN_BEACON_INTERVAL));
    }

    #[test]
    fn lahar_routing_handle_hop_limit_update_packet() {
        let mut lahar = LaharRouting::new();
        lahar.handle_hop_limit_update_packet(3, 0);
        assert_eq!(lahar.hop_limit(), 3);

        lahar.handle_hop_limit_update_packet(2, 1);
        assert_eq!(lahar.hop_limit(), 3);
    }

