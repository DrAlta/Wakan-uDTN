use macroquad::prelude::*;
use qol::AsA;
use std::env;

use wakan_sim::wakan::scoms_tree_node2::{Scoms2Config, ScomsTreeNode, ScomsTreePacket};
use wakan_sim::wakan_sim::{Frontend, Graph, NodeId, RawNode, WakamSim, WirelessNode, SIM_SIZE};

#[macroquad::main("SCoMS v2 Sim")]
pub async fn main() {
    let args: Vec<String> = env::args().collect();
    let graph: Graph<ScomsTreePacket, ScomsTreeNode, Scoms2Config> =
        if let Some(filename) = args.get(1).cloned() {
            let json_str = std::fs::read_to_string(&filename)
                .unwrap_or_else(|_| panic!("Failed to read JSON file: {}", filename));
            let raw_nodes: Vec<RawNode<Scoms2Config>> =
                serde_jsonrc::from_str(&json_str).expect("Invalid JSON format");

            Graph::from_raw_nodes(raw_nodes)
        } else {
            Graph::generate_random_graph(
                (0..SIM_SIZE)
                    .map(|x| {
                        (
                            x.as_a::<NodeId>(),
                            ScomsTreeNode::new(x.as_a::<NodeId>(), ()),
                        )
                    })
                    .collect(),
                screen_width(),
                screen_height(),
                15.0,
            )
        };
    let mut sim = WakamSim::new(graph);

    loop {
        sim.tick_sim().await
    }
}
