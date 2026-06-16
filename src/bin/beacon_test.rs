use wakan_sim::wakan::modules::beacon_throttling::BeaconThrottling;

fn main() {
    let mut a = BeaconThrottling::<4000, 2000>::new();
    let mut b = BeaconThrottling::<4000, 2000>::new();
    b.time_of_next_beacon = 754;
    let mut time_line = Vec::new();
    let mut todo = Vec::new();
    //for end = [1_u8];
    loop {
        a.compute_time_of_next_beacon();
        let next_a = a.time_of_next_beacon;
        b.compute_time_of_next_beacon();
        let next_b = b.time_of_next_beacon;
        todo.push((next_a, 'a'));
        todo.push((next_b, 'b'));
        todo.sort_by(|a, b| b.0.cmp(&a.0));
        for _ in 0..2 {
            let (c, y) = todo.pop().unwrap();
            if y == 'a' {
                a.time_of_last_hlu_broadcast = c;
                a.handle_beacon(c);
                b.handle_beacon(c);
            } else {
                b.time_of_last_hlu_broadcast = c;
                b.handle_beacon(c);
                a.handle_beacon(c);
            }
            time_line.push((c, y));
        }

        if next_a.max(next_b) > 80000 {
            break;
        }
    }
    //  println!("+5");
    time_line.sort_by_key(|a| a.0);
    //    println!("+6");
    let mut iter = time_line.into_iter();
    let mut lasttime = iter.next().unwrap().0;
    for (time, node) in iter {
        let between = time - lasttime;
        lasttime = time;
        for _ in 1..(between / 500) {
            print!("-");
        }
        print!("{node}")
    }
}
