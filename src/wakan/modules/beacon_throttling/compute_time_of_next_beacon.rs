#![allow(dead_code)]
use super::BeaconThrottling;
use crate::wakan_sim::Time;

impl<const TARGET_INTERVAL: Time, const MIN_BEACON_INTERVAL: Time>
    BeaconThrottling<TARGET_INTERVAL, MIN_BEACON_INTERVAL>
{
    pub fn compute_time_of_next_beacon(&mut self) {
        let delta = self
            .running_over_target_interval
            .max(self.running_under_target_interval) as Time;
        println!(
            "self.running_under_target_interval: {} self.running_over_target_interval: {}",
            self.running_under_target_interval, self.running_over_target_interval
        );
        match self
            .running_under_target_interval
            .cmp(&self.running_over_target_interval)
        {
            std::cmp::Ordering::Less => {
                //mean is greater than target interval so we need to speed up
                self.adjusted_beacon_interval -= delta;
                println!("interval to long self.adjusted_beacon_interval: self.adjusted_beacon_interval:{}", self.adjusted_beacon_interval);
            }
            std::cmp::Ordering::Equal => (),
            std::cmp::Ordering::Greater => {
                //mean is less than target interval so we need to slow down
                self.adjusted_beacon_interval += delta;
                println!(
                    "interval to short self.adjusted_beacon_interval: {}",
                    self.adjusted_beacon_interval
                );
            }
        }
        // we should always wait at least the minimum between beacons
        if self.adjusted_beacon_interval < MIN_BEACON_INTERVAL {
            self.adjusted_beacon_interval = MIN_BEACON_INTERVAL;
        }
        let last_beacon = self
            .time_of_last_hlu_received
            .max(self.time_of_last_hlu_broadcast);

        let mut next_strike = last_beacon + self.adjusted_beacon_interval;
        let nsa = last_beacon + MIN_BEACON_INTERVAL + MIN_BEACON_INTERVAL;
        self.time_of_next_beacon = next_strike.max(nsa);
    }
}
