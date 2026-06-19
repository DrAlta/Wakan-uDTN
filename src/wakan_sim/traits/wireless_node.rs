use std::rc::Rc;

use crate::wakan_sim::{NodeId, Radio, RecievedTime, Time, Transmission};

pub trait WirelessNode<Packet, Config> {
    fn tick(
        &mut self,
        now: Time,
        recieved_packets: Vec<(RecievedTime, Rc<Packet>, Radio)>,
    ) -> Result<Vec<Transmission<Packet>>, String>;
    fn new(id: NodeId, config: Config) -> Self;
}
