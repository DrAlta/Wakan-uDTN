use wakan_sim::wakan::modules::beacon_throttling::BeaconThrottling;

fn main() {
    let mut a = BeaconThrottling::<4000, 2000>::new();
    let mut b = BeaconThrottling::<4000, 2000>::new();
    let mut c = BeaconThrottling::<4000, 2000>::new();
    b.time_of_next_beacon = 754;
    c.time_of_next_beacon = 754 + 356;
    let mut time_line = Vec::new();
    let mut todo = Vec::new();
    a.compute_time_of_next_beacon();
    let next_a = a.time_of_next_beacon;
    b.compute_time_of_next_beacon();
    let next_b = b.time_of_next_beacon;
    c.compute_time_of_next_beacon();
    let next_c = c.time_of_next_beacon;
    todo.push((next_a, 'a'));
    todo.push((next_b, 'b'));
    todo.push((next_c, 'c'));
    let foo = 9900_000;
    for end in [foo, foo + 80_000] {
        time_line = Vec::new();
        loop {
            a.compute_time_of_next_beacon();
            let next_a = a.time_of_next_beacon;
            b.compute_time_of_next_beacon();
            let next_b = b.time_of_next_beacon;
            c.compute_time_of_next_beacon();
            let next_c = c.time_of_next_beacon;
            todo.push((next_a, 'a'));
            todo.push((next_b, 'b'));
            todo.push((next_c, 'c'));
            todo.sort_by(|a, b| b.0.cmp(&a.0));
            //println!("{todo:?}");
            for _ in 0..3 {
                let (t, y) = todo.pop().unwrap();
                if y == 'a' {
                    a.handle_self_beacon(t);
                    b.handle_remote_beacon(t);
                    c.handle_remote_beacon(t);
                } else if y == 'b' {
                    b.handle_self_beacon(t);
                    a.handle_remote_beacon(t);
                    c.handle_remote_beacon(t);
                } else {
                    c.handle_self_beacon(t);
                    a.handle_remote_beacon(t);
                    b.handle_remote_beacon(t);
                }
                time_line.push((t, y));
            }
            if next_a.max(next_b) > end {
                break;
            }
        }
    }
    time_line.sort_by_key(|a| a.0);
    //    println!("+6");
    let mut iter = time_line.into_iter();
    let mut lasttime = iter.next().unwrap().0;
    for (time, node) in iter {
        let between = time - lasttime;
        lasttime = time;
        //  for _ in 1 .. (between/500) {
        //    print!("-");
        //}
        print!("{node} {between}")
    }
}
