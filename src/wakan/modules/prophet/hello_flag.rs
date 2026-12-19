#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelloFlag {
    Syn,    // 0b00: Initiate link setup
    SynAck, // 0b01: Acknowledge SYN and propose parameters
    Ack,    // 0b10: Confirm link establishment / keepalive
    RstAck, // 0b11: Reset / reject session
}
