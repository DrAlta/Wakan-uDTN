use std::collections::{HashMap, HashSet};
use rand::prelude::*;

type NodeId = u64;
pub fn generate_well_connected_directed_graph<R:Rng>(mut a: Vec<NodeId>, rng: &mut R)-> HashMap<NodeId, HashSet<NodeId>>{
    need_to_make_this_return_an_Graph()
    a.dedup();
    a.shuffle(rng);
    let mut graph: HashMap<NodeId, HashSet<NodeId>> = a.iter().map(
        |a| 
        (
            a.clone(),
            HashSet::new()
        )
    ).collect();

    let outward_root = a.pop().unwrap();
    let inward_root = a.choose(rng).unwrap().clone();

    let mut b = vec![outward_root.clone()];
    for x1 in a {
        let parent = b.choose(rng).unwrap();
        graph.get_mut(parent)
            .unwrap()
            .insert(x1.clone());
        b.push(x1);
    }
    let mut c = vec![inward_root];
    b.shuffle(rng);
    for x2 in b {
        if x2 == inward_root {
            continue
        }
        
        let child = c.choose(rng).unwrap();

        graph.get_mut(&x2)
            .unwrap()
            .insert(child.clone());
        c.push(x2)
    }
    let mut d = Vec::new();
    c.shuffle(rng);
    for x3 in c.into_iter().filter(|c2| c2 != & inward_root) {
        if x3 == outward_root {
            d.push(x3);
            break;
        }
        d.push(x3);
    }
    let mut last = inward_root;
    for x4 in d {
        graph.get_mut(&last)
            .unwrap()
            .insert(x4.clone());
        last = x4;
    }

    graph
}