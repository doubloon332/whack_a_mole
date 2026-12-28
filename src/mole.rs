// Mole - defines the moles that get hit with Whacker

use rand::random_range;

use std::time::{Duration, Instant};

const MOLE_DEFAULT_NAME: &str = "Ed";
const MOLE_DEFAULT_HP: u32 = 100;
const MOLE_DEFAULT_STARTING_POS_X: u32 = 0;
const MOLE_DEFAULT_STARTING_POS_Y: u32 = 0;

// how long each stage lasts, ms
const RISE_TIME: u32 = 400;
const MOLE_DEFAULT_MIN_DWELL: u32 = 1500; // fully up
const MOLE_DEFAULT_MAX_DWELL: u32 = 3000;
const SINK_TIME: u32 = 400;
const MIN_DOWN_TIME: u32 = 2000;
const MAX_DOWN_TIME: u32 = 5000;

// the stages a mole repeats, in order
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoleStage {
    Down,
    Rising,
    Up,
    Sinking,
}

#[derive(Debug, Clone)]
pub struct Mole {
    pub name: String,        // human-readable name
    pub hp: u32,             // hit points
    pub min_dwell_time: u32, // minimum time the mole will stay fully up, ms
    pub max_dwell_time: u32, // maximum time the mole will stay fully up, ms
    pub hole_index: usize,   // moles are index-linked to holes for occupying
    pub stage: MoleStage,
    pub stage_started_at: Instant,
    pub stage_ends_at: Instant,
    pub height: f32, // how far out of the hole the mole is, 0.0 (hidden) to 1.0 (fully up)
    pub pos_x: u32,
    pub pos_y: u32,
}

impl Default for Mole {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            name: String::from(MOLE_DEFAULT_NAME),
            hp: MOLE_DEFAULT_HP,
            min_dwell_time: MOLE_DEFAULT_MIN_DWELL,
            max_dwell_time: MOLE_DEFAULT_MAX_DWELL,
            hole_index: 0,
            stage: MoleStage::Down,
            stage_started_at: now,
            stage_ends_at: now + random_millis(MIN_DOWN_TIME, MAX_DOWN_TIME),
            height: 0.0,
            pos_x: MOLE_DEFAULT_STARTING_POS_X,
            pos_y: MOLE_DEFAULT_STARTING_POS_Y,
        }
    }
}

impl Mole {
    pub fn new() -> Self {
        Self::default()
    }

    // move on through any stages that have ended; returns whether the mole's height changed
    pub fn update(&mut self, now: Instant) -> bool {
        while now >= self.stage_ends_at {
            self.start_next_stage();
        }
        let old_height = self.height;
        self.height = self.height_at(now);
        self.height != old_height
    }

    // the next stage starts when the last one was due to end, so late updates don't cause drift
    fn start_next_stage(&mut self) {
        let (stage, duration) = match self.stage {
            MoleStage::Down => (MoleStage::Rising, millis(RISE_TIME)),
            MoleStage::Rising => (
                MoleStage::Up,
                random_millis(self.min_dwell_time, self.max_dwell_time),
            ),
            MoleStage::Up => (MoleStage::Sinking, millis(SINK_TIME)),
            MoleStage::Sinking => (MoleStage::Down, random_millis(MIN_DOWN_TIME, MAX_DOWN_TIME)),
        };
        self.stage = stage;
        self.stage_started_at = self.stage_ends_at;
        self.stage_ends_at += duration;
    }

    fn height_at(&self, now: Instant) -> f32 {
        let stage_duration = self.stage_ends_at - self.stage_started_at;
        let progress = (now - self.stage_started_at).div_duration_f32(stage_duration);
        match self.stage {
            MoleStage::Down => 0.0,
            MoleStage::Rising => progress,
            MoleStage::Up => 1.0,
            MoleStage::Sinking => 1.0 - progress,
        }
    }
}

fn random_millis(min: u32, max: u32) -> Duration {
    millis(random_range(min..=max))
}

fn millis(ms: u32) -> Duration {
    Duration::from_millis(ms.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    // enough random schedules to catch one that's out of range
    const SAMPLES: usize = 1000;

    #[test]
    fn starts_down_for_a_random_time_within_the_down_range() {
        for _ in 0..SAMPLES {
            let before = Instant::now();
            let mole = Mole::new();
            let after = Instant::now();

            assert_eq!((mole.stage, mole.height), (MoleStage::Down, 0.0));
            assert!(mole.stage_ends_at >= before + millis(MIN_DOWN_TIME));
            assert!(mole.stage_ends_at <= after + millis(MAX_DOWN_TIME));
        }
    }

    #[test]
    fn repeats_the_four_stages_with_times_within_each_range() {
        let mut mole = Mole {
            min_dwell_time: 200,
            max_dwell_time: 300,
            ..Mole::new()
        };
        let stages = [
            (MoleStage::Rising, RISE_TIME..=RISE_TIME),
            (MoleStage::Up, 200..=300),
            (MoleStage::Sinking, SINK_TIME..=SINK_TIME),
            (MoleStage::Down, MIN_DOWN_TIME..=MAX_DOWN_TIME),
        ];

        for (stage, range) in stages.iter().cycle().take(SAMPLES) {
            let due = mole.stage_ends_at;
            let previous = mole.stage;
            mole.update(due - millis(1));
            assert_eq!(mole.stage, previous);

            mole.update(due);

            assert_eq!(mole.stage, *stage);
            let duration = mole.stage_ends_at - due;
            assert!(duration >= millis(*range.start()) && duration <= millis(*range.end()));
        }
    }

    #[test]
    fn up_and_down_times_vary() {
        for before in [MoleStage::Rising, MoleStage::Sinking] {
            let durations: HashSet<Duration> = (0..SAMPLES)
                .map(|_| {
                    let mole = mole_after(before);
                    mole.stage_ends_at - mole.stage_started_at
                })
                .collect();

            assert!(durations.len() > 1);
        }
    }

    #[test]
    fn height_changes_steadily_only_while_rising_and_sinking() {
        for (before, heights) in [
            (MoleStage::Down, [0.0, 0.25, 0.5, 0.75]),
            (MoleStage::Rising, [1.0; 4]),
            (MoleStage::Up, [1.0, 0.75, 0.5, 0.25]),
            (MoleStage::Sinking, [0.0; 4]),
        ] {
            let mut mole = mole_after(before);
            let quarter = (mole.stage_ends_at - mole.stage_started_at) / 4;

            for (i, expected) in (0..).zip(heights) {
                mole.update(mole.stage_started_at + quarter * i);

                assert!(
                    (mole.height - expected).abs() < 0.001,
                    "{:?} at {i}/4: {}",
                    mole.stage,
                    mole.height
                );
            }
        }
    }

    #[test]
    fn update_reports_only_changes_in_height() {
        let mut mole = mole_after(MoleStage::Down);
        let start = mole.stage_started_at;

        assert!(!mole.update(start), "just started rising");
        assert!(mole.update(start + millis(RISE_TIME / 2)), "partly up");
        assert!(mole.update(start + millis(RISE_TIME)), "fully up");
        assert!(!mole.update(mole.stage_ends_at - millis(1)), "still up");
    }

    #[test]
    fn late_updates_do_not_delay_the_schedule() {
        let mut mole = Mole::new();
        let due = mole.stage_ends_at;

        mole.update(due + millis(RISE_TIME / 2));

        assert_eq!((mole.stage, mole.height), (MoleStage::Rising, 0.5));
        assert_eq!(mole.stage_ends_at, due + millis(RISE_TIME));
    }

    #[test]
    fn a_very_late_update_catches_up_on_missed_stages() {
        let mut mole = Mole::new();
        let fully_up_at = mole.stage_ends_at + millis(RISE_TIME);

        mole.update(fully_up_at + millis(1));

        assert_eq!((mole.stage, mole.height), (MoleStage::Up, 1.0));
        assert_eq!(mole.stage_started_at, fully_up_at);
    }

    // a mole that has just finished a stage
    fn mole_after(stage: MoleStage) -> Mole {
        let mut mole = Mole {
            stage,
            ..Mole::new()
        };
        mole.update(mole.stage_ends_at);
        mole
    }
}
