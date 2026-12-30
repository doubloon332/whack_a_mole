// Mole - defines the moles that get hit with Whacker

use crate::animation::{
    LEAVING_FRAME, SAUCEPAN_FRAME, SAUCEPAN_FRAMES, STUNNED_PART, WHACKED_FRAME, WHACKED_FRAMES,
    WINCE, frame_at,
};
use crate::config::{GameConfig, MoleTimings};
use crate::message_format::MoleLook;

use rand::rngs::SmallRng;
use rand::{RngExt, SeedableRng};

use std::time::{Duration, Instant};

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
    Whacked, // only after a mole is whacked: its reaction, before the new mole starts underground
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
    pub pop_ups_left: u32, // after any it's in the middle of; it escapes at the end of the last one
    pub rose_at: Instant,  // when it last started to
    pub leaving: Option<u32>, // the frame of its flashing eyes & suitcase, during its last pop-up
    pub height: f32,       // how far out of the hole the mole is, 0.0 (hidden) to 1.0 (fully up)
    pub last_hit_at: Option<Instant>,
    pub was_hit_this_time: bool, // since it last started to rise; only for the Debug panel
    pub is_injured: bool,
    pub has_saucepan: bool, // on its head
    pub saucepan_lost_at: Option<Instant>,
    pub flying_saucepan: Option<u32>, // the frame of its flight, once it's been knocked off
    pub look: MoleLook,
    pub pos_x: u32,
    pub pos_y: u32,
    pub rng: SmallRng, // decides how long it stays up & down
}

// what happened to a mole during an update
pub struct MoleUpdate {
    pub looks_changed: bool, // its height, reaction to a hit, flashing suitcase or flying saucepan
    pub escaped: bool,       // it's gone for good, and stays as it is until it's replaced
}

impl Mole {
    // the generator is only used to seed the mole's own
    pub fn new(config: &GameConfig, now: Instant, rng: &mut SmallRng) -> Self {
        let timings = config.mole_timings.clone();
        let mut rng = SmallRng::from_rng(rng);
        Self {
            name: String::from(MOLE_DEFAULT_NAME),
            hp: config.mole_hp,
            hole_index: 0,
            stage: MoleStage::Down,
            stage_started_at: now,
            stage_ends_at: now + rng.random_range(timings.down.clone()),
            timings,
            pop_ups_left: config.pop_ups_per_mole,
            rose_at: now,
            leaving: None,
            height: 0.0,
            last_hit_at: None,
            was_hit_this_time: false,
            is_injured: false,
            has_saucepan: config.has_saucepans,
            saucepan_lost_at: None,
            flying_saucepan: None,
            look: MoleLook::Unhurt,
            pos_x: MOLE_DEFAULT_STARTING_POS_X,
            pos_y: MOLE_DEFAULT_STARTING_POS_Y,
            rng,
        }
    }

    // take some damage; a saucepan comes off at the first hit, and saves the mole from a black eye
    pub fn hit(&mut self, damage: u32, now: Instant) {
        self.hp = self.hp.saturating_sub(damage);
        self.last_hit_at = Some(now);
        self.was_hit_this_time = true;
        if self.has_saucepan {
            self.has_saucepan = false;
            self.saucepan_lost_at = Some(now);
        } else {
            self.is_injured = true;
        }
    }

    // swap a whacked mole for a new one, which starts underground in the same hole once the old one's
    // reaction is over; the old mole springs up first, so it can be seen however low it was hit
    pub fn replace_whacked(&mut self, config: &GameConfig, name: String, now: Instant) {
        *self = Self {
            stage: MoleStage::Whacked,
            stage_ends_at: now + WHACKED_FRAME * WHACKED_FRAMES,
            height: 1.0,
            look: MoleLook::Whacked { frame: 0 },
            ..self.next_mole(config, name, now)
        };
    }

    // swap an escaped mole for a new one, which has been underground since the old one left
    pub fn replace_escaped(&mut self, config: &GameConfig, name: String) {
        *self = self.next_mole(config, name, self.stage_ends_at);
    }

    // the one that moves into the same hole
    fn next_mole(&mut self, config: &GameConfig, name: String, now: Instant) -> Self {
        Self {
            name,
            hole_index: self.hole_index,
            // the old one's may still be in the air
            saucepan_lost_at: self.saucepan_lost_at,
            flying_saucepan: self.flying_saucepan,
            ..Self::new(config, now, &mut self.rng)
        }
    }

    // move on through any stages that have ended, unless the mole escapes at the end of one
    pub fn update(&mut self, now: Instant) -> MoleUpdate {
        // a late tick can skip whole cycles, even ending at the same height
        while now >= self.stage_ends_at {
            if self.stage == MoleStage::Sinking && self.pop_ups_left == 0 {
                return MoleUpdate {
                    looks_changed: true,
                    escaped: true,
                };
            }
            self.start_next_stage();
        }
        let (old_height, old_look, old_leaving) = (self.height, self.look, self.leaving);
        self.height = self.height_at(now);
        self.look = self.look_at(now);
        self.leaving = (self.pop_ups_left == 0)
            .then(|| frame_at(now.saturating_duration_since(self.rose_at), LEAVING_FRAME));
        let saucepan_moved = self.update_saucepan(now);
        MoleUpdate {
            looks_changed: saucepan_moved
                || self.height != old_height
                || self.leaving != old_leaving
                || self.height > 0.0 && self.look != old_look,
            escaped: false,
        }
    }

    // move a flying saucepan on, even if the mole itself is standing still, returning whether it moved
    pub fn update_saucepan(&mut self, now: Instant) -> bool {
        let old_frame = self.flying_saucepan;
        self.flying_saucepan = self
            .saucepan_lost_at
            .map(|lost_at| frame_at(now.saturating_duration_since(lost_at), SAUCEPAN_FRAME))
            .filter(|&frame| frame < SAUCEPAN_FRAMES);
        self.flying_saucepan != old_frame
    }

    // the next stage starts when the last one was due to end, so late updates don't cause drift
    fn start_next_stage(&mut self) {
        let (stage, duration) = match self.stage {
            MoleStage::Down => (MoleStage::Rising, self.timings.rise),
            MoleStage::Rising => {
                let duration = self.rng.random_range(self.timings.up.clone());
                (MoleStage::Up, duration)
            }
            MoleStage::Up => (MoleStage::Sinking, self.timings.sink),
            MoleStage::Sinking | MoleStage::Whacked => {
                let duration = self.rng.random_range(self.timings.down.clone());
                (MoleStage::Down, duration)
            }
        };
        self.trace_next_stage(stage, duration);
        if stage == MoleStage::Rising {
            self.was_hit_this_time = false;
            self.pop_ups_left = self.pop_ups_left.saturating_sub(1);
            self.rose_at = self.stage_ends_at;
        }
        self.stage = stage;
        self.stage_started_at = self.stage_ends_at;
        self.stage_ends_at += duration;
    }

    // The Debug panel only hears of a mole that's stayed up for as long as it dared, as every stage of
    // every mole would drown out the rest. The log file has them all.
    fn trace_next_stage(&self, next: MoleStage, duration: Duration) {
        tracing::debug!(
            mole = %self.name,
            from = ?self.stage,
            to = ?next,
            for_s = duration.as_secs_f64(),
        );
        if next == MoleStage::Sinking {
            tracing::info!(
                mole = %self.name,
                from = ?self.stage,
                to = ?next,
                up_for_s = (self.stage_ends_at - self.stage_started_at).as_secs_f64(),
                untouched = !self.was_hit_this_time,
            );
        }
    }

    fn height_at(&self, now: Instant) -> f32 {
        let stage_duration = self.stage_ends_at - self.stage_started_at;
        let progress = (now - self.stage_started_at).div_duration_f32(stage_duration);
        match self.stage {
            MoleStage::Down => 0.0,
            MoleStage::Rising => progress,
            MoleStage::Up => 1.0,
            MoleStage::Sinking => 1.0 - progress,
            MoleStage::Whacked => ((1.0 - progress) / (1.0 - STUNNED_PART)).min(1.0),
        }
    }

    fn look_at(&self, now: Instant) -> MoleLook {
        match self.last_hit_at {
            _ if self.stage == MoleStage::Whacked => MoleLook::Whacked {
                frame: frame_at(now - self.stage_started_at, WHACKED_FRAME),
            },
            Some(hit_at) if now < hit_at + WINCE => MoleLook::Wincing,
            _ if self.is_injured => MoleLook::Injured,
            _ if self.has_saucepan => MoleLook::InSaucepan,
            _ => MoleLook::Unhurt,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Difficulty;
    use crate::tracing_layer::testing::Listener;
    use std::collections::HashSet;

    // enough random schedules to catch one that's out of range
    const SAMPLES: usize = 1000;

    const TINY_TIME: Duration = Duration::from_millis(1);

    fn new_mole() -> Mole {
        mole_with(&GameConfig::default())
    }

    fn mole_with(config: &GameConfig) -> Mole {
        Mole::new(config, Instant::now(), &mut rand::make_rng())
    }

    #[test]
    fn starts_with_the_configured_hp() {
        let config = GameConfig {
            mole_hp: 7,
            ..GameConfig::default()
        };

        assert_eq!(mole_with(&config).hp, 7);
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
        let mut mole = mole_with(&GameConfig {
            mole_timings: MoleTimings {
                down: millis(10)..=millis(20),
                rise: millis(30),
                up: millis(40)..=millis(50),
                sink: millis(60),
            },
            pop_ups_per_mole: SAMPLES as u32, // more than it gets round to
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

        assert!(!mole.update(start).looks_changed, "just started rising");
        assert!(
            mole.update(start + mole.timings.rise / 2).looks_changed,
            "partly up"
        );
        assert!(
            mole.update(start + mole.timings.rise).looks_changed,
            "fully up"
        );
        assert!(
            !mole.update(mole.stage_ends_at - TINY_TIME).looks_changed,
            "still up"
        );
    }

    #[test]
    fn a_hit_mole_winces_then_stays_injured_without_changing_its_schedule() {
        for before in [MoleStage::Down, MoleStage::Rising, MoleStage::Up] {
            let mut mole = mole_after(before);
            let mut unhurt = mole.clone();
            let hit_at = mole.stage_started_at + Duration::from_millis(10);
            mole.hit(50, hit_at);

            for (elapsed, look, changed) in [
                (Duration::ZERO, MoleLook::Wincing, true),
                (WINCE - TINY_TIME, MoleLook::Wincing, false),
                (WINCE, MoleLook::Injured, true),
                (WINCE + TINY_TIME, MoleLook::Injured, false),
            ] {
                let now = hit_at + elapsed;
                let height_changed = unhurt.update(now).looks_changed;
                assert_eq!(mole.update(now).looks_changed, changed || height_changed);
                assert_eq!(mole.look, look);
                assert_eq!(mole.height, unhurt.height);
                assert_eq!(mole.stage, unhurt.stage);
                assert_eq!(mole.stage_ends_at, unhurt.stage_ends_at);
            }
        }
    }

    // a mole in a saucepan that has just come all the way up
    fn mole_in_saucepan() -> (Mole, Instant) {
        let mut mole = Mole {
            stage: MoleStage::Rising,
            ..mole_with(&GameConfig::for_level(Difficulty::Hard, 1))
        };
        let now = mole.stage_ends_at;
        mole.update(now);
        (mole, now)
    }

    #[test]
    fn the_first_hit_knocks_off_a_saucepan_and_leaves_an_ordinary_mole() {
        let (mut mole, now) = mole_in_saucepan();
        assert_eq!(mole.look, MoleLook::InSaucepan);
        assert_eq!(mole.flying_saucepan, None);

        mole.hit(50, now);
        assert!(mole.update(now).looks_changed);
        assert_eq!((mole.hp, mole.look), (100, MoleLook::Wincing));
        assert_eq!(mole.flying_saucepan, Some(0));
        mole.update(now + SAUCEPAN_FRAME * SAUCEPAN_FRAMES);
        assert_eq!(mole.look, MoleLook::Unhurt);
        assert_eq!(mole.flying_saucepan, None);

        let now = now + SAUCEPAN_FRAME * SAUCEPAN_FRAMES;
        mole.hit(50, now);
        mole.update(now + WINCE);
        assert_eq!((mole.hp, mole.look), (50, MoleLook::Injured));
        assert_eq!(mole.flying_saucepan, None, "there was only one");
    }

    #[test]
    fn a_saucepan_keeps_flying_after_its_mole_is_whacked_and_the_next_mole_has_its_own() {
        let (mut mole, now) = mole_in_saucepan();
        mole.hit(50, now);

        let config = GameConfig::for_level(Difficulty::Hard, 1);
        mole.replace_whacked(&config, "Dot".into(), now);
        mole.update(now + SAUCEPAN_FRAME);

        assert_eq!(mole.flying_saucepan, Some(1));
        assert!(matches!(mole.look, MoleLook::Whacked { .. }));
        mole.update(mole.stage_ends_at);
        mole.update(mole.stage_ends_at);
        assert_eq!(mole.look, MoleLook::InSaucepan);
        assert_eq!(mole.flying_saucepan, None);
    }

    #[test]
    fn a_saucepan_still_has_to_be_drawn_once_its_mole_has_gone() {
        let (mut mole, _) = mole_in_saucepan();
        mole.update(mole.stage_ends_at);
        let gone = mole.stage_ends_at;
        mole.hit(50, gone - TINY_TIME);
        mole.update(gone);
        assert_eq!(mole.height, 0.0);

        assert!(mole.update(gone + SAUCEPAN_FRAME).looks_changed);
        assert!(!mole.update(gone + SAUCEPAN_FRAME).looks_changed);
    }

    #[test]
    fn a_whacked_mole_is_stunned_in_full_view_then_drops() {
        let now = Instant::now();
        let whacked_time = WHACKED_FRAME * WHACKED_FRAMES;
        let mut mole = mole_after(MoleStage::Down); // barely showing
        mole.replace_whacked(&GameConfig::default(), "Dot".into(), now);
        assert_eq!(mole.look, MoleLook::Whacked { frame: 0 });
        assert_eq!(mole.height, 1.0);

        assert!(!mole.update(now + TINY_TIME).looks_changed);
        assert!(mole.update(now + WHACKED_FRAME).looks_changed);
        assert_eq!(mole.look, MoleLook::Whacked { frame: 1 });
        assert_eq!(mole.height, 1.0);

        let mut height = mole.height;
        for frame in 7..WHACKED_FRAMES {
            mole.update(now + WHACKED_FRAME * frame);
            assert_eq!(mole.look, MoleLook::Whacked { frame });
            assert!(mole.height < height);
            height = mole.height;
        }

        let update = mole.update(now + whacked_time);
        assert!(update.looks_changed);
        assert!(!update.escaped);
        assert_eq!((mole.stage, mole.height), (MoleStage::Down, 0.0));
        assert_eq!(mole.look, MoleLook::Unhurt);
        assert_eq!(mole.stage_started_at, now + whacked_time);
        let down = mole.stage_ends_at - mole.stage_started_at;
        assert!(mole.timings.down.contains(&down));
    }

    // let a mole that's underground come up & go back down, returning whether it escaped
    fn pop_up(mole: &mut Mole) -> bool {
        for stage in [MoleStage::Rising, MoleStage::Up, MoleStage::Sinking] {
            assert!(!mole.update(mole.stage_ends_at).escaped);
            assert_eq!(mole.stage, stage);
        }
        mole.update(mole.stage_ends_at).escaped
    }

    #[test]
    fn escapes_after_its_last_pop_up_unless_it_was_whacked() {
        for damage in [0, 50] {
            let config = GameConfig {
                pop_ups_per_mole: 3,
                ..GameConfig::default()
            };
            let mut mole = mole_with(&config);
            mole.hit(damage, mole.stage_started_at);

            let escaped = [(); 3].map(|_| pop_up(&mut mole));

            assert_eq!(escaped, [false, false, true], "{damage} damage");
            assert_eq!(mole.hp, config.mole_hp - damage, "damage lasts");
        }
    }

    #[test]
    fn flashes_steadily_throughout_its_last_pop_up_and_never_before() {
        let mut mole = new_mole();
        mole.pop_ups_left = 2;
        assert!(!pop_up(&mut mole));
        assert_eq!(mole.leaving, None);
        let rose_at = mole.stage_ends_at;

        for frame in 0.. {
            let now = rose_at + LEAVING_FRAME * frame;
            if mole.stage == MoleStage::Sinking && now >= mole.stage_ends_at {
                break;
            }
            // even while it's standing still
            assert!(mole.update(now).looks_changed, "frame {frame}");
            assert_eq!(mole.leaving, Some(frame));
        }

        mole.replace_whacked(&GameConfig::default(), "Dot".into(), rose_at);
        mole.update(rose_at);
        assert_eq!(mole.leaving, None);
    }

    #[test]
    fn a_new_mole_moves_in_after_an_escape_with_its_own_pop_ups() {
        let config = GameConfig::for_level(Difficulty::Hard, 1);
        let mut mole = Mole {
            hole_index: 4,
            ..mole_with(&config)
        };
        mole.hit(50, mole.stage_started_at);
        while !pop_up(&mut mole) {}
        let left_at = mole.stage_ends_at;

        mole.replace_escaped(&config, "Dot".into());

        assert_eq!((mole.name.as_str(), mole.hole_index), ("Dot", 4));
        assert_eq!((mole.hp, mole.has_saucepan), (config.mole_hp, true));
        assert_eq!((mole.stage, mole.height), (MoleStage::Down, 0.0));
        assert_eq!(mole.stage_started_at, left_at);
        let down = mole.stage_ends_at - left_at;
        assert!(mole.timings.down.contains(&down));
        for _ in 1..config.pop_ups_per_mole {
            assert!(!pop_up(&mut mole));
        }
        assert!(pop_up(&mut mole));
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

    #[test]
    fn only_a_mole_on_its_way_back_down_is_worth_a_line_in_the_panel() {
        let millis = Duration::from_millis;
        let mut mole = mole_after(MoleStage::Down);
        mole.name = "Diana".into();
        mole.timings.up = millis(2100)..=millis(2100);
        mole.pop_ups_left = 3;
        let mut listener = Listener::new();

        // the second time round it's hit, and the third time that no longer counts
        for expected in ["untouched", "hit but not whacked", "untouched"] {
            mole.update(mole.stage_ends_at);
            assert_eq!((mole.stage, listener.lines().len()), (MoleStage::Up, 0));
            if expected != "untouched" {
                mole.hit(50, mole.stage_started_at);
            }
            mole.update(mole.stage_ends_at);
            assert_eq!(
                listener.lines(),
                [format!("MOLE Diana Up → Sinking, up for 2.1s, {expected}")]
            );
            mole.update(mole.stage_ends_at);
            mole.update(mole.stage_ends_at);
            assert_eq!((mole.stage, listener.lines().len()), (MoleStage::Rising, 0));
        }
    }

    #[test]
    fn a_hit_only_counts_for_the_stay_it_happened_in_however_late_the_update() {
        let second = Duration::from_secs(1);
        let mut mole = mole_after(MoleStage::Rising);
        mole.name = "Diana".into();
        mole.stage_ends_at = mole.stage_started_at + second;
        mole.timings = MoleTimings {
            down: second..=second,
            rise: second,
            up: second..=second,
            sink: second,
        };
        // The Game was stuck, so by now it's due to be up for the second time. The player still saw it
        // up for the first, so that's when it was hit.
        let next_stay = mole.stage_started_at + second * 4;
        mole.hit(50, next_stay + second / 2);
        let mut listener = Listener::new();

        mole.update(next_stay + second * 6);

        assert_eq!(
            listener.lines(),
            [
                "MOLE Diana Up → Sinking, up for 1.0s, hit but not whacked",
                "MOLE Diana Up → Sinking, up for 1.0s, untouched",
                "MOLE Diana Up → Sinking, up for 1.0s, untouched",
            ]
        );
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
