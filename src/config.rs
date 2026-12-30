// GameConfig - every setting that decides how hard the game is, in one place

use std::ops::RangeInclusive;
use std::time::Duration;

// ---- Settings to tune by playing ----

// More levels make it harder to win.
pub const NUM_LEVELS: u32 = 5;

// Hardness counts steps from the play-tested baseline (Medium level 3).
// It's the level minus BASE_LEVEL plus the difficulty offset, currently -4 to +4.
// Higher hardness means more moles and shorter stages.

// Lower the baseline level to make every level harder.
const BASE_LEVEL: u32 = 3;
// Raise an offset to make that difficulty harder from the start.
const EASY_OFFSET: i32 = -2;
const MEDIUM_OFFSET: i32 = 0;
const HARD_OFFSET: i32 = 2;

// More moles (one per hole) make it harder to keep up.
// Raise the minimum to make the easiest levels busier.
pub const MIN_MOLES: u64 = 5;
// Raise the play-tested count of 8 at hardness zero to add moles across levels.
const BASE_MOLES: i32 = 8;

// Raise the starting target to require more whacks on every level.
const BASE_WHACKS: u32 = 10;
// Added once per level, including level 1. Raise it for steeper goals.
const WHACKS_PER_LEVEL: u32 = 5;
// More HP makes a mole harder to finish off.
const MOLE_HP: u32 = 100;
// Moles on Hard wear saucepans, which the first hit knocks off.
const HARD_MOLE_HP: u32 = 150;
// Less damage per hit means more hits to whack a mole.
const WHACKER_DAMAGE: u32 = 50;
// More points per whack raises the score without changing difficulty.
const POINTS_PER_WHACK: u32 = 100;
// A mole escapes if it goes back down this many times without being whacked. Its damage lasts, so
// lower this to give less time to finish each mole off.
const POP_UPS_PER_MOLE: u32 = 3;
// The escape that reaches this limit loses the game. Each level starts again from none.
const MAX_ESCAPES: u32 = 3;

// Play-tested stage lengths at hardness zero, in milliseconds.
// Shorter waits underground bring moles back faster.
const DOWN_MS: RangeInclusive<u64> = 2000..=5000;
// A faster rise gives less time to hit a mole on the way up.
const RISE_MS: u64 = 400;
// Shorter stays above ground leave less time for a second hit.
const UP_MS: RangeInclusive<u64> = 1500..=3000;
// A faster retreat makes last-second hits harder.
const SINK_MS: u64 = 400;
// Below 1, each step up in hardness is faster (0.92 cuts stage lengths by 8%).
// Lower values make positive hardness harder and negative hardness easier.
const TIME_FACTOR: f64 = 0.92;
// Makes every stage on Hard last longer, to leave time for the third hit. Lower it to make Hard harder.
const HARD_TIME_STRETCH: f64 = 1.3;

// How many holes are in each row of the garden, by the total number of holes. Every row is centered.
// Fewer, shorter rows leave room for bigger moles, but more than 5 across don't fit an 80x24 terminal.
pub const GARDEN_ROWS: [&[u16]; 26] = [
    &[],
    &[1],
    &[2],
    &[3],
    &[2, 2],
    &[3, 2],
    &[3, 3],
    &[2, 3, 2],
    &[3, 2, 3],
    &[3, 3, 3],
    &[3, 4, 3],
    &[4, 3, 4],
    &[4, 4, 4],
    &[4, 5, 4],
    &[4, 3, 3, 4],
    &[5, 5, 5],
    &[4, 4, 4, 4],
    &[3, 4, 3, 4, 3],
    &[4, 5, 5, 4],
    &[3, 4, 5, 4, 3],
    &[5, 5, 5, 5],
    &[4, 4, 5, 4, 4],
    &[4, 5, 4, 5, 4],
    &[5, 4, 5, 4, 5],
    &[5, 5, 4, 5, 5],
    &[5, 5, 5, 5, 5],
];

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
    pub has_saucepans: bool, // on the moles' heads, until the first hit
    pub whacker_damage: u32, // taken off a mole's HP by each hit
    pub points_per_whack: u32,
    pub pop_ups_per_mole: u32, // before it escapes
    pub max_escapes: u32,
    pub whacks_to_clear: u32,
    pub mole_timings: MoleTimings,
}

// The baseline for working out the other levels & difficulties: play testing put these settings, with
// 8 holes & the default MoleTimings, at the middle of a medium game.
impl Default for GameConfig {
    fn default() -> Self {
        Self::for_level(Difficulty::Medium, BASE_LEVEL)
    }
}

impl GameConfig {
    // the settings for one level, counting from 1
    pub fn for_level(difficulty: Difficulty, level: u32) -> Self {
        let offset = match difficulty {
            Difficulty::Easy => EASY_OFFSET,
            Difficulty::Medium => MEDIUM_OFFSET,
            Difficulty::Hard => HARD_OFFSET,
        };
        let hardness = level as i32 - BASE_LEVEL as i32 + offset;
        let has_saucepans = difficulty == Difficulty::Hard;
        let (mole_hp, time_stretch) = if has_saucepans {
            (HARD_MOLE_HP, HARD_TIME_STRETCH)
        } else {
            (MOLE_HP, 1.0)
        };
        Self {
            num_moles: (BASE_MOLES + hardness).max(MIN_MOLES as i32) as u64,
            mole_hp,
            has_saucepans,
            whacker_damage: WHACKER_DAMAGE,
            points_per_whack: POINTS_PER_WHACK,
            pop_ups_per_mole: POP_UPS_PER_MOLE,
            max_escapes: MAX_ESCAPES,
            whacks_to_clear: BASE_WHACKS + WHACKS_PER_LEVEL * level,
            mole_timings: MoleTimings::for_hardness(hardness, time_stretch),
        }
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
        Self::for_hardness(0, 1.0)
    }
}

impl MoleTimings {
    fn for_hardness(hardness: i32, stretch: f64) -> Self {
        let factor = stretch * TIME_FACTOR.powi(hardness);
        let scaled = |ms| Duration::from_millis(ms).mul_f64(factor);
        Self {
            down: scaled(*DOWN_MS.start())..=scaled(*DOWN_MS.end()),
            rise: scaled(RISE_MS),
            up: scaled(*UP_MS.start())..=scaled(*UP_MS.end()),
            sink: scaled(SINK_MS),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardness_scales_the_board_and_every_stage() {
        for (difficulty, offset) in [
            (Difficulty::Easy, -2),
            (Difficulty::Medium, 0),
            (Difficulty::Hard, 2),
        ] {
            for level in 1..=5 {
                let config = GameConfig::for_level(difficulty, level);
                let hardness = level as i32 - 3 + offset;
                assert_eq!(config.num_moles, (8 + hardness).max(5) as u64);
                // a saucepan takes a third hit, so there's more time to land it
                let is_hard = difficulty == Difficulty::Hard;
                let (hp, stretch) = if is_hard { (150, 1.3) } else { (100, 1.0) };
                assert_eq!(config.has_saucepans, is_hard);
                let factor = stretch * 0.92_f64.powi(hardness);
                let scaled = |ms| Duration::from_millis(ms).mul_f64(factor);
                let timings = config.mole_timings;
                assert_eq!(timings.down, scaled(2000)..=scaled(5000));
                assert_eq!(timings.rise, scaled(400));
                assert_eq!(timings.up, scaled(1500)..=scaled(3000));
                assert_eq!(timings.sink, scaled(400));
                assert_eq!(config.pop_ups_per_mole, 3);
                assert_eq!(
                    (
                        config.mole_hp,
                        config.whacker_damage,
                        config.points_per_whack,
                        config.max_escapes
                    ),
                    (hp, 50, 100, 3)
                );
            }
        }
    }
}
