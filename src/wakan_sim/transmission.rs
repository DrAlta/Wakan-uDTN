use std::fmt;

use crate::wakan_sim::ScheduledTransmitionTime;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Transmission<P> {
    pub when: ScheduledTransmitionTime,
    pub packet: P,
}

impl<P> Transmission<P> {
    pub fn new(when: ScheduledTransmitionTime, packet: P) -> Self {
        Self { when, packet }
    }
}

impl<P: std::fmt::Display> fmt::Display for Transmission<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Transmission of {} at {}", self.packet, self.when)
    }
}

impl<P> From<(ScheduledTransmitionTime, P)> for Transmission<P> {
    fn from((when, packet): (ScheduledTransmitionTime, P)) -> Self {
        Self { when, packet }
    }
}
