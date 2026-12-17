
    use super::*;

    #[test]
    fn test_toroidal_wrap_around_mean_and_recentered_sd() {
        // Points straddling the 0.0 / 1.0 seam on both X and Y axes
        let pts = [
            Point2D::new(0.98, 0.99),
            Point2D::new(0.02, 0.01),
            Point2D::new(0.99, 0.00),
            Point2D::new(0.01, 0.00),
        ];

        let dist = ToroidalDist2D::from_points(&pts, None).expect("non-empty points");

        // Circular mean must wrap cleanly to ~0.0 (not 0.50 as linear averaging would produce)
        let dx = dist::wrapped_diff(dist.mean.0, 0.0).abs();
        let dy = dist::wrapped_diff(dist.mean.1, 0.0).abs();
        assert!(dx < 1e-6, "expected wrapped X mean near 0.0, got {}", dist.mean.0);
        assert!(dy < 1e-6, "expected wrapped Y mean near 0.0, got {}", dist.mean.1);

        // Re-centered Euclidean SD should be small (~0.0158 on X, ~0.00707 on Y)
        assert!(dist.sd.0 < 0.02, "expected tight wrapped X sd, got {}", dist.sd.0);
        assert!(dist.sd.1 < 0.01, "expected tight wrapped Y sd, got {}", dist.sd.1);
    }

    #[test]
    fn test_directional_kl_likelihood_asymmetry() {
        let wide_pop = ToroidalDist2D::new((0.5, 0.5), (0.20, 0.20));
        let tight_sample = ToroidalDist2D::new((0.52, 0.48), (0.14, 0.14));

        // Drawing a moderately tighter sample centered near a wide population is plausible
        let l_sample_from_pop = wide_pop.sample_likelihood(&tight_sample);
        assert!(
            l_sample_from_pop > 0.5,
            "expected plausible sample likelihood, got {l_sample_from_pop}"
        );

        // Conversely, drawing a wide sample from a tight population is much less likely
        let very_tight_pop = ToroidalDist2D::new((0.5, 0.5), (0.04, 0.04));
        let wide_sample = ToroidalDist2D::new((0.5, 0.5), (0.25, 0.25));
        let l_outlier = very_tight_pop.sample_likelihood(&wide_sample);
        assert!(
            l_outlier < 1e-4,
            "expected near-zero likelihood for wide sample from tight pop, got {l_outlier}"
        );
    }

    #[test]
    fn test_nybble_truncation_and_midpoint_rehydration() {
        let original = ToroidalDist2D::new((0.375, 0.8125), (0.125, 0.25));

        let q64 = TruncatedDistId::from_dist(&original, PrecisionTier::Bits64);
        assert_eq!(q64.to_bytes().len(), 8);

        let q48 = q64.truncate_to(PrecisionTier::Bits48);
        assert_eq!(q48.to_bytes().len(), 6);

        let q32 = q48.truncate_to(PrecisionTier::Bits32);
        assert_eq!(q32.to_bytes().len(), 4);

        let q16 = q32.truncate_to(PrecisionTier::Bits16);
        assert_eq!(q16.to_bytes().len(), 2);

        // Round-trip wire serialization check for all tiers
        for q in [q64, q48, q32, q16] {
            let wire = q.to_bytes();
            let decoded = TruncatedDistId::from_bytes(&wire, q.tier).expect("valid wire bytes");
            assert_eq!(q, decoded);
        }

        // At 16 bits (4 bits per component = 16 bins of width 1/16 = 0.0625),
        // 0.375 falls in bin 6 [0.375, 0.4375), whose midpoint is 6.5 / 16 = 0.40625
        let rehydrated_16 = q16.rehydrate();
        assert!((rehydrated_16.mean.0 - 0.40625).abs() < 1e-6);
    }

    #[test]
    fn test_clique_size_estimation_and_weighted_decay() {
        let full_clique = ToroidalDist2D::new((0.40, 0.60), (0.15, 0.15));
        let mut tracker = CliqueState::new(full_clique, 12);

        // Observing a tight sub-cluster (sd = 0.05) with k = 3 should NOT shrink est_size to 3
        let partial_subcluster = ToroidalDist2D::new((0.41, 0.59), (0.05, 0.05));
        tracker.observe(&partial_subcluster, 3);
        assert!(
            tracker.est_size > 8.0,
            "partial subcluster should preserve larger est_size, got {}",
            tracker.est_size
        );

        // Observing k = 0 should leave state completely unchanged
        let before = tracker;
        tracker.observe(&partial_subcluster, 0);
        assert_eq!(tracker, before);
    }

    #[test]
    fn test_conflu_session_peer_leave_vs_self_departure() {
        let self_pt = Point2D::new(0.20, 0.20);
        let mut session = ConfluSession::new(self_pt, 0.15);

        // Build a meeting spot centered around (0.20, 0.20)
        session.peer_join(1, Point2D::new(0.18, 0.22));
        session.peer_join(2, Point2D::new(0.22, 0.18));
        session.peer_join(3, Point2D::new(0.19, 0.21));
        session.peer_join(4, Point2D::new(0.21, 0.19));

        // 1. One peer leaves -> remaining peers still represent the meeting spot
        assert_eq!(session.peer_leave(4), LeaveOutcome::PeerDeparted);

        // 2. Now the local node walks away with a far-off co-traveler (0.75, 0.75)
        // and leaves the original cluster (1, 2, 3) behind
        session.peer_join(5, Point2D::new(0.75, 0.75));
        assert_eq!(session.peer_leave(1), LeaveOutcome::PeerDeparted);
        assert_eq!(session.peer_leave(2), LeaveOutcome::PeerDeparted);

        match session.peer_leave(3) {
            LeaveOutcome::SelfDeparted(finalized_conflu) => {
                // Finalized ConfluId should reflect the original ~0.20 cluster
                assert!((finalized_conflu.mean.0 - 0.20).abs() < 0.08);
            }
            other => panic!("expected SelfDeparted when leaving original cluster, got {other:?}"),
        }

        // New session now contains only co-traveler 5
        assert_eq!(session.current_peer_count(), 1);
        assert_eq!(session.historical_peer_count(), 1);
    }
