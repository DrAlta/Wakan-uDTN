use super::BeaconThrottling;
use crate::wakan_sim::Time;

impl<const TARGET_INTERVAL: Time, const MIN_BEACON_INTERVAL: Time>
    BeaconThrottling<TARGET_INTERVAL, MIN_BEACON_INTERVAL>
{
    pub fn handle_self_beacon(&mut self, now: Time) {
        self.handle_beacon_i(now);
        self.time_of_last_hlu_broadcast = now;
    }
    pub fn handle_remote_beacon(&mut self, now: Time) {
        if
        // if the least recaives HLU was the precessor to our heartbead
        self.time_of_last_hlu_broadcast > self.time_of_last_hlu_received
        /*
        &&
        // and the successor if not more that 4 mean intervals after precessor.
        // 1 is when we expt use to heat beat then 2 is when we excpt our succesor
        // but more that 4 and we assumes we just missed the HLU so don't update
        now <= self.time_of_last_hlu_received + (self.hlu_interval_welford * 4)
        */
        //&& (now % 13) !=0
        {
            //println!("adjusting midnight");
            let midpoint = (self.time_of_last_hlu_received + now) / 2;

            if midpoint < self.time_of_last_hlu_broadcast {
                let delta = (self.time_of_last_hlu_broadcast - midpoint).min(TARGET_INTERVAL / 4);
                //self.midnight = -(delta/4) as i32;
                self.adjusted_beacon_interval -= delta / 4;
            } else {
                let delta = (midpoint - self.time_of_last_hlu_broadcast).min(TARGET_INTERVAL / 4);
                //self.midnight = (delta/4) as i32;
                self.adjusted_beacon_interval += delta / 4;
                //panic!("we broadcasted too late");
            };
        }
        self.handle_beacon_i(now);
        self.time_of_last_hlu_received = now;
    }
    pub fn handle_beacon_i(&mut self, now: Time) {
        let last_beacon = self
            .time_of_last_hlu_received
            .max(self.time_of_last_hlu_broadcast);
        // update adjusted beacon interval
        if now < last_beacon {
            panic!("now before last beacon");
        }

        let current_interval = now - last_beacon;
        print!("current_interval: {current_interval} ");

        let diff = current_interval.abs_diff(TARGET_INTERVAL) as i16;
        if current_interval > TARGET_INTERVAL {
            self.running_over_target_interval =
                ((self.running_over_target_interval * 3) + diff) / 4;
            self.running_under_target_interval = (self.running_under_target_interval * 3) / 4;
        } else if current_interval < TARGET_INTERVAL {
            self.running_under_target_interval =
                ((self.running_under_target_interval * 3) + diff) / 4;
            self.running_over_target_interval = (self.running_over_target_interval * 3) / 4;
        } else {
            self.running_over_target_interval = (self.running_over_target_interval * 3) / 4;
            self.running_under_target_interval = (self.running_under_target_interval * 3) / 4;
        }
    }
}
