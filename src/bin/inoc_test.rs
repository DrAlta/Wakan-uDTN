#![allow(dead_code)]
const NUM_NODES: usize = 8; // 3-bit address space (0 to 7)

fn main() {
    let mut tables = [[[Option::<usize>::None; 2]; 2]; NUM_NODES];
    let config = (0..8).collect();

    fill_bucket(&config, &mut tables);
    panic!(
        r#"This is that start of a test of the new 2026-08-16 inoc protocal. 
before the ino routing table where removed. now only the bucket overlay tables are stored. 
I went thou an overvly comleates system that woudn't work and abandoned this test.


the test was you take asource and destation address and test the routing form source to dest on every lineir commination of a 3 bit address space using 1 bit buckets"#
    );
}
fn get_next_hop(
    dest: usize,
    address: usize,
    tables: &[[[Option<usize>; 2]; 2]; NUM_NODES],
) -> Option<usize> {
    let a_half = (address >> 2) & 1;
    let d_quarter = (dest >> 1) & 1;
    let d_half = (dest >> 2) & 1;
    if a_half == d_half {
        return tables[address][1][d_quarter].clone();
    }
    tables[address][0][d_half].clone()
}
fn fill_bucket(config: &Vec<usize>, tables: &mut [[[Option<usize>; 2]; 2]; NUM_NODES]) {
    for x in 0..NUM_NODES {
        let quarter = (x >> 1) & 1;
        let half = (x >> 2) & 1;
        let table = &mut tables[x];
        table[0][half] = Some(x);
        table[1][quarter] = Some(x);
    }
    let mut todo: Vec<usize> = (0..NUM_NODES).collect();

    loop {
        if todo.is_empty() {
            break;
        }
        let mut dirty = false;
        let x = todo.pop().unwrap();

        let half = (x >> 2) & 1;

        let mut neighbors = Vec::new();
        if x > 0 {
            let n = x - 1;
            neighbors.push(n);
        }
        if x < (NUM_NODES - 2) {
            let n = x + 1;
            neighbors.push(n);
        }
        for n in neighbors {
            for b in 0..2 {
                if tables[x][0][b].is_none() {
                    if let Some(thing) = tables[n][0][b] {
                        dirty = true;
                        tables[x][0][b] = Some(thing);
                    }
                }
            }
            let n_half = (x >> 2) & 1;
            if n_half == half {
                for b in 0..2 {
                    if tables[x][1][b].is_none() {
                        if let Some(thing) = tables[n][1][b] {
                            dirty = true;
                            tables[x][1][b] = Some(thing);
                        }
                    }
                }
            }
        }
        if dirty {
            let y = config.binary_search(&x).unwrap();
            if y > 0 {
                todo.push(config[y - 1])
            }
            if y < (NUM_NODES - 2) {
                todo.push(config[y + 1])
            }
        }
    }
}

const TEST_CONFIG: [[[Option<usize>; 2]; 2]; NUM_NODES] = [
    [
        // node 0
        [
            //root
            Some(0), //B0
            Some(1), //B1
        ],
        [
            //B0
            Some(0), //B00
            Some(1), //B01
        ],
    ],
    [
        //node 1
        [
            Some(1), //B0
            Some(2), //B1
        ],
        [
            Some(1), //B00
            Some(2), //B01
        ],
    ],
    [
        //node 2
        [
            Some(2), //B0
            Some(3), //B1
        ],
        [
            Some(1), //B00
            Some(2), //B01
        ],
    ],
    [
        //node 3
        [
            Some(3), //B0
            Some(4), //B1
        ],
        [
            Some(2), //B00
            Some(3), //B01
        ],
    ],
    [
        // node 4
        [
            Some(3), //B0
            Some(4), //B1
        ],
        [
            Some(4), //B10
            Some(5), //B11
        ],
    ],
    [
        //node 5
        [
            Some(4), //B0
            Some(5), //B1
        ],
        [
            Some(5), //B10
            Some(6), //B11
        ],
    ],
    [
        //node 6
        [
            Some(5), //B0
            Some(6), //B1
        ],
        [
            Some(5), //B10
            Some(6), //B11
        ],
    ],
    [
        // node 7
        [
            Some(6), //B0
            Some(7), //B1
        ],
        [
            Some(6), //B10
            Some(7), //B11
        ],
    ],
];
