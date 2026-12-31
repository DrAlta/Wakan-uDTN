use std::rc::Rc;

use crate::wakan_sim::{RecievedTime, Transmission};

pub trait Radio<Packet, const RADIO_ID: usize> {
    fn queue_rx(&mut self, recieved_packets: Vec<(RecievedTime, Rc<Packet>)>)
        -> Result<(), String>;
    fn drain_tx(&mut self) -> Result<Vec<Transmission<Packet>>, String>;
}
