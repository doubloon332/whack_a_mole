// Mole - defines the moles that get hit with Whacker

use crate::config::{GameConfig, MoleTimings};

use rand::random_range;

use std::time::Instant;

const MOLE_DEFAULT_NAME: &str = "Ed";
const MOLE_DEFAULT_STARTING_POS_X: u32 = 0;
const MOLE_DEFAULT_STARTING_POS_Y: u32 = 0;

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
    pub name: String,      // human-readable name
    pub hp: u32,           // hit points
    pub hole_index: usize, // moles are index-linked to holes for occupying
    pub timings: MoleTimings,
    pub stage: MoleStage,
    pub stage_started_at: Instant,
    pub stage_ends_at: Instant,
    pub height: f32, // how far out of the hole the mole is, 0.0 (hidden) to 1.0 (fully up)
    pub pos_x: u32,
    pub pos_y: u32,
}

// what happened to a mole during an update
pub struct MoleUpdate {
    pub height_changed: bool,
    pub escapes: u32,
}

impl Mole {
    pub fn new(config: &GameConfig) -> Self {
        Self::new_at(config, Instant::now())
    }

    fn new_at(config: &GameConfig, now: Instant) -> Self {
        let timings = config.mole_timings.clone();
        Self {
            name: String::from(MOLE_DEFAULT_NAME),
            hp: config.mole_hp,
            hole_index: 0,
            stage: MoleStage::Down,
            stage_started_at: now,
            stage_ends_at: now + random_range(timings.down.clone()),
            timings,
            height: 0.0,
            pos_x: MOLE_DEFAULT_STARTING_POS_X,
            pos_y: MOLE_DEFAULT_STARTING_POS_Y,
        }
    }

    // swap a whacked mole for a new one, which starts underground in the same hole
    pub fn replace_whacked(&mut self, config: &GameConfig, name: String, now: Instant) {
        *self = Self {
            name,
            hole_index: self.hole_index,
            ..Self::new_at(config, now)
        };
    }

    // move on through any stages that have ended, counting each time the mole got away
    pub fn update(&mut self, now: Instant) -> MoleUpdate {
        // a late tick can skip whole cycles, even ending at the same height
        let mut escapes = 0;
        while now >= self.stage_ends_at {
            if self.stage == MoleStage::Sinking {
                escapes += 1;
            }
            self.start_next_stage();
        }
        let old_height = self.height;
        self.height = self.height_at(now);
        MoleUpdate {
            height_changed: self.height != old_height,
            escapes,
        }
    }

    // the next stage starts when the last one was due to end, so late updates don't cause drift
    fn start_next_stage(&mut self) {
        let (stage, duration) = match self.stage {
            MoleStage::Down => (MoleStage::Rising, self.timings.rise),
            MoleStage::Rising => (MoleStage::Up, random_range(self.timings.up.clone())),
            MoleStage::Up => (MoleStage::Sinking, self.timings.sink),
            MoleStage::Sinking => (MoleStage::Down, random_range(self.timings.down.clone())),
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::time::Duration;

    // enough random schedules to catch one that's out of range
    const SAMPLES: usize = 1000;

    const TINY_TIME: Duration = Duration::from_millis(1);

    fn new_mole() -> Mole {
        Mole::new(&GameConfig::default())
    }

    #[test]
    fn starts_with_the_configured_hp() {
        let config = GameConfig {
            mole_hp: 7,
            ..GameConfig::default()
        };

        assert_eq!(Mole::new(&config).hp, 7);
    }

    #[test]
    fn starts_down_for_a_random_time_within_the_down_range() {
        for _ in 0..SAMPLES {
            let before = Instant::now();
            let mole = new_mole();
            let after = Instant::now();

            assert_eq!((mole.stage, mole.height), (MoleStage::Down, 0.0));
            assert!(mole.stage_ends_at >= before + *mole.timings.down.start());
            assert!(mole.stage_ends_at <= after + *mole.timings.down.end());
        }
    }

    #[test]
    fn repeats_the_four_stages_with_the_configured_times() {
        let millis = Duration::from_millis;
        let mut mole = Mole::new(&GameConfig {
            mole_timings: MoleTimings {
                down: millis(10)..=millis(20),
                rise: millis(30),
                up: millis(40)..=millis(50),
                sink: millis(60),
            },
            ..GameConfig::default()
        });
        let stages = [
            (MoleStage::Rising, millis(30)..=millis(30)),
            (MoleStage::Up, millis(40)..=millis(50)),
            (MoleStage::Sinking, millis(60)..=millis(60)),
            (MoleStage::Down, millis(10)..=millis(20)),
        ];

        for (stage, range) in stages.iter().cycle().take(SAMPLES) {
            let due = mole.stage_ends_at;
            let previous = mole.stage;
            mole.update(due - TINY_TIME);
            assert_eq!(mole.stage, previous);

            mole.update(due);

            assert_eq!(mole.stage, *stage);
            assert!(range.contains(&(mole.stage_ends_at - due)));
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

        assert!(!mole.update(start).height_changed, "just started rising");
        assert!(
            mole.update(start + mole.timings.rise / 2).height_changed,
            "partly up"
        );
        assert!(
            mole.update(start + mole.timings.rise).height_changed,
            "fully up"
        );
        assert!(
            !mole.update(mole.stage_ends_at - TINY_TIME).height_changed,
            "still up"
        );
    }

    #[test]
    fn late_updates_do_not_delay_the_schedule() {
        let mut mole = new_mole();
        let due = mole.stage_ends_at;

        mole.update(due + mole.timings.rise / 2);

        assert_eq!((mole.stage, mole.height), (MoleStage::Rising, 0.5));
        assert_eq!(mole.stage_ends_at, due + mole.timings.rise);
    }

    #[test]
    fn a_very_late_update_catches_up_on_missed_stages() {
        let mut mole = new_mole();
        let fully_up_at = mole.stage_ends_at + mole.timings.rise;

        mole.update(fully_up_at + TINY_TIME);

        assert_eq!((mole.stage, mole.height), (MoleStage::Up, 1.0));
        assert_eq!(mole.stage_started_at, fully_up_at);
    }

    // a mole that has just finished a stage
    fn mole_after(stage: MoleStage) -> Mole {
        let mut mole = Mole {
            stage,
            ..new_mole()
        };
        mole.update(mole.stage_ends_at);
        mole
    }
}
