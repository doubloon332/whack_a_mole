// GameConfig - every setting that decides how hard the game is, in one place

use std::ops::RangeInclusive;
use std::time::Duration;

// how many levels there are to clear before the game is won
pub const NUM_LEVELS: u32 = 5;

// where a game starts; every level after that is harder
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    #[default]
    Medium,
    Hard,
}

impl Difficulty {
    pub const ALL: [Self; 3] = [Self::Easy, Self::Medium, Self::Hard];

    pub fn name(self) -> &'static str {
        match self {
            Self::Easy => "Easy",
            Self::Medium => "Medium",
            Self::Hard => "Hard",
        }
    }
}

#[derive(Debug, Clone)]
pub struct GameConfig {
    pub num_moles: u64, // and as many holes
    pub mole_hp: u32,
    pub whacker_damage: u32, // taken off a mole's HP by each hit
    pub points_per_whack: u32,
    pub max_escapes: u32, // only shown for now; the losing rule will come from play testing
    pub mole_timings: MoleTimings,
}

// The baseline for working out the other levels & difficulties: play testing put these settings, with
// 8 holes & the default MoleTimings, at the middle of a medium game.
impl Default for GameConfig {
    fn default() -> Self {
        Self {
            num_moles: 8,
            mole_hp: 100,
            whacker_damage: 50,
            points_per_whack: 100,
            max_escapes: 50, // a starting guess, not part of the baseline
            mole_timings: MoleTimings::default(),
        }
    }
}

impl GameConfig {
    // the settings for one level, counting from 1
    pub fn for_level(_difficulty: Difficulty, _level: u32) -> Self {
        Self::default() // every level is the same until the levels are built
    }
}

// how long a mole spends in each stage; ranges are picked from at random every time
#[derive(Debug, Clone)]
pub struct MoleTimings {
    pub down: RangeInclusive<Duration>,
    pub rise: Duration,
    pub up: RangeInclusive<Duration>,
    pub sink: Duration,
}

impl Default for MoleTimings {
    fn default() -> Self {
        Self {
            down: Duration::from_millis(2000)..=Duration::from_millis(5000),
            rise: Duration::from_millis(400),
            up: Duration::from_millis(1500)..=Duration::from_millis(3000),
            sink: Duration::from_millis(400),
        }
    }
}
