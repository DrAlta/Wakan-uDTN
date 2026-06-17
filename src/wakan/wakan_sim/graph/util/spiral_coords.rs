#[derive(Debug)]
pub struct SpiralCoords {
    x: i64,
    y: i64,
    dx: i64,
    dy: i64,
    steps_left: u32,
    steps_current: u32,
    turn_count: u32,
}

impl SpiralCoords {
    pub fn new() -> Self {
        Self {
            x: 0,
            y: 0,
            dx: 1, // Start moving right
            dy: 0,
            steps_left: 1,
            steps_current: 1,
            turn_count: 0,
        }
    }
}

impl Iterator for SpiralCoords {
    type Item = [i64; 2];

    fn next(&mut self) -> Option<Self::Item> {
        let current_pos = [self.x, self.y];

        // Advance to the next position
        self.x += self.dx;
        self.y += self.dy;
        self.steps_left -= 1;

        // Check if it is time to turn 90 degrees counter-clockwise
        if self.steps_left == 0 {
            let temp = self.dx;
            self.dx = -self.dy;
            self.dy = temp;

            self.turn_count += 1;

            // Step length increases by 1 after every 2 turns
            if self.turn_count % 2 == 0 {
                self.steps_current += 1;
            }
            self.steps_left = self.steps_current;
        }

        Some(current_pos)
    }
}
/*
fn main() {
    // Print the first 9 coordinates to verify the spiral sequence
    let coords: Vec<[i64; 2]> = SpiralCoords::new().take(25).collect();
    let mut f = [['.';5];5];
    for [x,y] in coords {
        f[(y+2) as usize][(x+2) as usize] = '*';
    }
    let mut idx = 0;
    for row in f {
        for x in row {
            print!("{x}");
        }println!("");
    }
}
*/
