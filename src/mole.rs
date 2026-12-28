// Mole - defines the moles that get hit with Whacker

use rand::random_range;

use std::time::{Duration, Instant};

const MOLE_DEFAULT_NAME: &str = "Ed";
const MOLE_DEFAULT_HP: u32 = 100;
const MOLE_DEFAULT_MIN_DWELL: u32 = 500;
const MOLE_DEFAULT_MAX_DWELL: u32 = 1500;
// how long a mole stays down between appearances, ms
const MIN_DOWN_TIME: u32 = 1000;
const MAX_DOWN_TIME: u32 = 4000;
const MOLE_DEFAULT_STARTING_POS_X: u32 = 0;
const MOLE_DEFAULT_STARTING_POS_Y: u32 = 0;

#[derive(Debug, Clone)]
pub struct Mole {
    pub name: String,        // human-readable name
    pub hp: u32,             // hit points
    pub min_dwell_time: u32, // minimum time the mole will stay up, ms
    pub max_dwell_time: u32, // maximum time the mole will stay up, ms
    pub hole_index: usize,   // moles are index-linked to holes for occupying
    pub is_up: bool,
    pub next_move_at: Instant, // when the mole next pops up or goes back down
    pub pos_x: u32,
    pub pos_y: u32,
}

impl Default for Mole {
    fn default() -> Self {
        Self {
            name: String::from(MOLE_DEFAULT_NAME),
            hp: MOLE_DEFAULT_HP,
            min_dwell_time: MOLE_DEFAULT_MIN_DWELL,
            max_dwell_time: MOLE_DEFAULT_MAX_DWELL,
            hole_index: 0,
            is_up: false,
            next_move_at: Instant::now() + random_millis(MIN_DOWN_TIME, MAX_DOWN_TIME),
            pos_x: MOLE_DEFAULT_STARTING_POS_X,
            pos_y: MOLE_DEFAULT_STARTING_POS_Y,
        }
    }
}

impl Mole {
    pub fn new() -> Self {
        Self::default()
    }

    // pop up or go back down if it's time to; returns whether the mole moved
    pub fn update(&mut self, now: Instant) -> bool {
        if now < self.next_move_at {
            return false;
        }
        self.is_up = !self.is_up;
        let wait = if self.is_up {
            random_millis(self.min_dwell_time, self.max_dwell_time)
        } else {
            random_millis(MIN_DOWN_TIME, MAX_DOWN_TIME)
        };
        self.next_move_at = now + wait;
        true
    }
}

fn random_millis(min: u32, max: u32) -> Duration {
    Duration::from_millis(random_range(min..=max).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    // enough random schedules to catch one that's out of range
    const SAMPLES: usize = 1000;

    #[test]
    fn starts_down_for_a_random_time_within_the_down_range() {
        for _ in 0..SAMPLES {
            let before = Instant::now();
            let mole = Mole::new();
            let after = Instant::now();

            assert!(!mole.is_up);
            assert!(mole.next_move_at >= before + Duration::from_millis(MIN_DOWN_TIME.into()));
            assert!(mole.next_move_at <= after + Duration::from_millis(MAX_DOWN_TIME.into()));
        }
    }

    #[test]
    fn moves_exactly_when_due() {
        let mut mole = Mole::new();
        let due = mole.next_move_at;

        assert!(!mole.update(due - Duration::from_millis(1)));
        assert!(!mole.is_up);

        assert!(mole.update(due));
        assert!(mole.is_up);
    }

    #[test]
    fn repeats_with_random_times_within_each_range() {
        let mut mole = Mole {
            min_dwell_time: 200,
            max_dwell_time: 300,
            ..Mole::new()
        };
        let (mut up_times, mut down_times) = (vec![], vec![]);

        for _ in 0..SAMPLES {
            let popped_up = mole.next_move_at;
            assert!(mole.update(popped_up) && mole.is_up);
            let went_down = mole.next_move_at;
            assert!(mole.update(went_down) && !mole.is_up);

            up_times.push((went_down - popped_up).as_millis());
            down_times.push((mole.next_move_at - went_down).as_millis());
        }

        assert!(up_times.iter().all(|t| (200..=300).contains(t)));
        let down_range = MIN_DOWN_TIME.into()..=MAX_DOWN_TIME.into();
        assert!(down_times.iter().all(|t| down_range.contains(t)));
        assert!(up_times.iter().any(|&t| t != up_times[0]));
        assert!(down_times.iter().any(|&t| t != down_times[0]));
    }
}
