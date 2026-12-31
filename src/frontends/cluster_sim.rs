use std::collections::BTreeSet;

use macroquad::prelude::*;
use qol::logy;

use crate::frontends::util::{draw_graph_edges, draw_graph_nodes, draw_parent_visuals};
use crate::tools::detect_cycles::detect_cycles_with_roots;
use crate::wakan_sim::{Cluster, Parent, Radio, Time, WakamSim, WirelessNode};

pub async fn tick_sim<
    Cid,
    P: std::fmt::Debug + Ord + PartialEq + Eq + PartialOrd,
    N: WirelessNode<P, C> + Radio<P, 0> + Ord + PartialEq + Eq + PartialOrd + Parent + Cluster<Cid>,
    C,
>(
    arrow_head_size: f32,
    node_size: f32,
    time_per_tick: f32,
    sim: &mut WakamSim<P, N, C>,
) {
    let mut time = 0.0;

    let mut sim_time: Time = 0;
    let mut last_roots = BTreeSet::new();
    loop {
        clear_background(WHITE);

        draw_graph_edges(sim.get_graph());
        draw_graph_nodes(node_size, sim.get_graph());
        draw_parent_visuals(arrow_head_size, node_size, sim.get_graph());

        println!(
            // ToDo
            "{:?}",
            {
                let _ = sim
                    .get_graph()
                    .all_nodes()
                    .map(|x| x.wireless_node.get_cluster_id());
            }
        );

        time += get_frame_time();
        if time >= time_per_tick {
            time -= time_per_tick;
            sim.tick(sim_time);
            sim_time += 1;
        }
        //assert_ne!(sim_time, 10);

        let x = sim
            .get_graph()
            .all_nodes()
            .filter_map(|node| Some((node.id.clone(), node.wireless_node.get_parent()?)))
            .collect();
        let (cycles_ka, new_roots) = detect_cycles_with_roots(&x);
        if new_roots != last_roots {
            logy!(
                "info-parent-sim",
                "\nnew roots:{new_roots:?}(note:doesn't include lone nodes)"
            );
            last_roots = new_roots;
        }
        if cycles_ka {
            logy!("info", "\nCycles found!");
        }
        /*        if sim_time % 10 == 0 {
            println!("step:{sim_time}");
        }*/
        next_frame().await
    }
}
