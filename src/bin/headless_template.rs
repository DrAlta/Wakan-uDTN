use std::env;

use qol::AsA;
use wakan_sim::wakan::{FloodConfig, FloodNode, FloodPacket};
use wakan_sim::wakan_sim::{Graph, NodeId, RawNode, Time, WakamSim, WirelessNode};

pub fn main() {
    let args: Vec<String> = env::args().collect();
    let graph: Graph<FloodPacket, FloodNode, FloodConfig> =
        if let Some(filename) = args.get(1).cloned() {
            let json_str = std::fs::read_to_string(&filename)
                .unwrap_or_else(|_| panic!("Failed to read JSON file: {}", filename));
            let raw_nodes: Vec<RawNode<FloodConfig>> =
                serde_jsonrc::from_str(&json_str).expect("Invalid JSON format");

            Graph::from_raw_nodes(raw_nodes)
        } else {
            Graph::generate_random_graph(
                (0..25_u32)
                    .map(|x| (x.as_a::<NodeId>(), FloodNode::new(x.as_a::<NodeId>(), ())))
                    .collect(),
                640.0,
                480.0,
                15.0,
            )
        };

    let mut sim_time: Time = 0;
    let mut sim = WakamSim::new(graph);

    loop {
        sim.tick(sim_time);
        sim_time += 1;
        //assert_ne!( sim_time, 5)
        if sim.scheduled_receptions.is_empty() {
            break;
        }
    }
}
