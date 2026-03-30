use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LaharPacket {
    HopLimitUpdate { requested_hop_limit: u8 },
}

impl fmt::Display for LaharPacket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LaharPacket::HopLimitUpdate {
                requested_hop_limit,
            } => {
                write!(
                    f,
                    "HopLimitUpdate{{requested_hop_limit:{requested_hop_limit}}}",
                )
            }
        }
    }
}
