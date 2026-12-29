// Hole position & occupancy - used by Game
// hole origin is 0,0 at top left

#[derive(Debug)]
pub struct Hole {
    pub pos_x: u16, // in half holes, so that rows of different lengths can be centered
    pub pos_y: u16,
    pub occupied: bool,
}

impl Hole {
    pub fn new(x: u16, y: u16) -> Self {
        Self {
            pos_x: x,
            pos_y: y,
            occupied: false,
        }
    }
}
