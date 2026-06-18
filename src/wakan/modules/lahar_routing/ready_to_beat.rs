#![allow(dead_code)]
use crate::wakan::modules::lahar_routing::LaharRouting;
use crate::wakan_sim::Time;

impl LaharRouting {
    pub fn ready_to_beat(&self, now: Time) -> bool {
        self.beacon_throttling.ready_to_beat(now)
    }
}
