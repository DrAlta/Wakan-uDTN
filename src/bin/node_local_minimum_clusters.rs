use macroquad::prelude::*;
use qol::AsA;
use std::env;

use wakan_sim::wakan::{
    LocalMinimumClusterConfig, LocalMinimumClusterNode, LocalMinimumClusterPacket,
};
use wakan_sim::wakan_sim::{Frontend, Graph, NodeId, RawNode, WakamSim, WirelessNode, SIM_SIZE};

#[macroquad::main("Local Minimum Clusters Sim")]
pub async fn main() {
    let args: Vec<String> = env::args().collect();
    let graph: Graph<
        LocalMinimumClusterPacket,
        LocalMinimumClusterNode,
        LocalMinimumClusterConfig,
    > = if let Some(filename) = args.get(1).cloned() {
        let json_str = std::fs::read_to_string(&filename)
            .unwrap_or_else(|_| panic!("Failed to read JSON file: {}", filename));
        let raw_nodes: Vec<RawNode<LocalMinimumClusterConfig>> =
            serde_jsonrc::from_str(&json_str).expect("Invalid JSON format");

        Graph::from_raw_nodes(raw_nodes)
    } else {
        Graph::generate_random_graph(
            (0..SIM_SIZE)
                .map(|x| {
                    (
                        x.as_a::<NodeId>(),
                        LocalMinimumClusterNode::new(x.as_a::<NodeId>(), ()),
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
