use rand::prelude::*;
use std::collections::{BTreeSet, HashMap};

use crate::wakan_sim::{
    graph::{util::SpiralCoords, Graph},
    NodeId, RawNode, WirelessNode,
};

impl<P, N: WirelessNode<P, C>, C> Graph<P, N, C> {
    pub fn generate_well_connected_directed_graph<R: Rng>(
        mut a: Vec<(NodeId, C)>,
        spacing: f32,
        rng: &mut R,
    ) -> Graph<P, N, C> {
        //need_to_make_this_return_an_Graph()
        a.dedup_by(|(a, _), (b, _)| a == b);
        a.shuffle(rng);
        let mut graph: HashMap<NodeId, BTreeSet<NodeId>> = a
            .iter()
            .map(|(a, _config)| (a.clone(), BTreeSet::new()))
            .collect();

        let (outward_root, config) = a.pop().unwrap();
        let mut configs = HashMap::new();
        configs.insert(outward_root.clone(), config);
        let inward_root = a.choose(rng).unwrap().0.clone();

        let mut b = vec![outward_root.clone()];
        for (x1, config2) in a {
            configs.insert(x1.clone(), config2);

            let parent = b.choose(rng).unwrap();
            graph.get_mut(parent).unwrap().insert(x1.clone());
            b.push(x1);
        }
        let mut c = vec![inward_root.clone()];
        b.shuffle(rng);
        for x2 in b {
            if x2 == inward_root {
                continue;
            }

            let child = c.choose(rng).unwrap();

            graph.get_mut(&x2).unwrap().insert(child.clone());
            c.push(x2)
        }
        let mut d = Vec::new();
        c.shuffle(rng);
        for x3 in c.into_iter().filter(|c2| c2 != &inward_root) {
            if x3 == outward_root {
                d.push(x3);
                break;
            }
            d.push(x3);
        }
        let mut last = inward_root;
        for x4 in d {
            graph.get_mut(&last).unwrap().insert(x4.clone());
            last = x4;
        }

        let mut spiral = SpiralCoords::new();

        let raw_nodes = graph
            .into_iter()
            .map(|(id, outbound_links)| {
                let [x, y] = spiral.next().unwrap();
                let config = configs.remove(&id).unwrap();
                RawNode {
                    id,
                    x: x as f32 * spacing,
                    y: y as f32 * spacing,
                    outbound_links: outbound_links.into(),
                    config,
                }
            })
            .collect();

        Graph::from_raw_nodes(raw_nodes)
    }
}
