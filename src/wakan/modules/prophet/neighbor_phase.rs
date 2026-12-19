#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NeighborPhase {
    Down,        // No active contact or link timed out
    SynSent,     // Sent Hello(SYN), awaiting Hello(SYNACK)
    SynRcvd,     // Received Hello(SYN), sent Hello(SYNACK), awaiting ACK
    Established, // 3-way handshake complete; RIB & bundle exchange allowed
}
