use std::collections::BTreeSet;

use ghx_constrained_delaunay::{
    triangulation::TriangulationConfiguration, triangulation_from_2d_vertices,
    types::Vertex as Point,
};
use qol::AsA;
use rand::{Rng, SeedableRng};

use crate::wakan_sim::{Graph, Node, NodeId, /*RawNode,*/ WirelessNode};

impl<P, N: WirelessNode<P, C>, C> Graph<P, N, C> {
    pub fn generate_random_graph(
        nodes: Vec<(NodeId, N)>,
        width: f32,
        height: f32,
        min_dist: f32,
    ) -> Graph<P, N, C> {
        let min_dist_sqrd = min_dist * min_dist;
        let seed = [1; 32];
        let mut rng = rand::rngs::SmallRng::from_seed(seed);

        // Step 1: Create RawNodes with random positions
        let mut raw_nodes = Vec::<Node<P, N, C>>::new();
        // Place nodes with minimum distance constraint
        for (_node_id, wireless_node) in nodes {
            let x = rng.random_range(50.0..(width - 50.0));
            let y = rng.random_range(50.0..(height - 50.0));

            let too_close = raw_nodes.iter().any(|node: &Node<P, N, C>| {
                let dx = node.x - x;
                let dy = node.y - y;
                (dx * dx + dy * dy) < min_dist_sqrd.as_a()
            });

            if !too_close {
                let id = NodeId::from(raw_nodes.len());
                raw_nodes.push(Node::<P, N, C> {
                    id,
                    x: x.as_a(),
                    y: y.as_a(),
                    outbound_links: BTreeSet::new(),
                    pd: std::marker::PhantomData,
                    wireless_node,
                    inbound_links: Default::default(),
                    phantom: std::marker::PhantomData,
                });
            }
        }

        // Step 2: Run Delaunay triangulation on the node positions
        let vertices: Vec<Point> = raw_nodes
            .iter()
            .map(|node| Point {
                x: node.x.as_a::<f64>(),
                y: node.y.as_a::<f64>(),
            })
            .collect();

        let triangulation =
            triangulation_from_2d_vertices(&vertices, TriangulationConfiguration::default())
                .unwrap();

        // Step 3: Extract edges from triangles
        let mut edge_set = std::collections::HashSet::new();
        for indices in triangulation.triangles.iter() {
            for i in 0..3 {
                let a = NodeId::from(indices[i]);
                let b = NodeId::from(indices[(i + 1) % 3]);
                // Avoid duplicates and self-links
                if a != b {
                    edge_set.insert((a.clone(), b.clone()));
                    edge_set.insert((b, a));
                }
            }
        }

        // Step 4: Assign outbound links
        for (a, b) in &edge_set {
            raw_nodes[a.0 as usize].outbound_links.insert(b.clone());
            raw_nodes[b.0 as usize].outbound_links.insert(a.clone()); // Make it symmetric if desired
        }

        // Step 5: Build the full graph with inbound links
        Graph::new(
            raw_nodes
                .into_iter()
                .map(|node| (node.id.clone(), node))
                .collect(),
        )
    }
}
