// Card - how far the start screen, or a card, has got with its animation. Which one is up is for the
// Game to say, so this is only for show.

use crate::animation::{
    CHOOSE, CLEARED_ARRIVAL, IDLE_FRAME, LOST_ARRIVAL, MOLES_ENTER, PEEK, START_ARRIVAL,
    WAVE_FRAME, WON_ARRIVAL, frame_at, progress, settle,
};
use crate::config::Difficulty;
use crate::message_format::{CardSnapshot, Overlay};

use ratatui::layout::Position;

use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct Card {
    shown_at: Instant,
    arrival: Duration,
    idle_step: Duration,
    choice: Option<Choice>, // only on the start screen
    whacked_at: Option<Instant>,
    mouse: Option<Position>,
    pub snapshot: CardSnapshot, // how it looked at the last update
}

// the spade & the moles on their way to showing which difficulty is selected
#[derive(Debug)]
struct Choice {
    selected: Difficulty,
    moves_at: Instant,
    move_time: Duration,
    from: CardSnapshot, // how it looked before
}

impl Card {
    pub fn new(overlay: Overlay, now: Instant) -> Self {
        let snapshot = CardSnapshot::default();
        let (arrival, choice) = match overlay {
            Overlay::Start { selected } => {
                let choice = Choice {
                    selected,
                    moves_at: now + MOLES_ENTER,
                    move_time: START_ARRIVAL.saturating_sub(MOLES_ENTER),
                    from: snapshot,
                };
                (START_ARRIVAL, Some(choice))
            }
            Overlay::LevelCleared { .. } => (CLEARED_ARRIVAL, None),
            Overlay::Won { .. } => (WON_ARRIVAL, None),
            Overlay::Lost { .. } => (LOST_ARRIVAL, None),
        };
        Self {
            shown_at: now,
            idle_step: if matches!(overlay, Overlay::Won { .. }) {
                WAVE_FRAME
            } else {
                IDLE_FRAME
            },
            arrival,
            choice,
            whacked_at: None,
            mouse: None,
            snapshot,
        }
    }

    // mark where the mouse is
    pub fn point_at(&mut self, mouse: Option<Position>) {
        self.mouse = mouse;
    }

    // bring the spade down on a difficulty's mole, wherever they both were
    pub fn whack(&mut self, selected: Difficulty, now: Instant) {
        self.choose(selected, now);
        if let Some(choice) = &mut self.choice {
            choice.move_time = Duration::ZERO; // progress() counts this as already done
        }
        self.whacked_at = Some(now);
    }

    // start moving to another difficulty from wherever everything is now
    pub fn choose(&mut self, selected: Difficulty, now: Instant) {
        self.choice = Some(Choice {
            selected,
            moves_at: now,
            move_time: CHOOSE,
            from: self.snapshot,
        });
    }

    // work out how it looks now, returning whether that's any different
    pub fn update(&mut self, now: Instant) -> bool {
        let old_snapshot = self.snapshot;
        let elapsed = now.saturating_duration_since(self.shown_at);
        self.snapshot.age = elapsed.min(self.arrival);
        self.snapshot.idle_frame = frame_at(elapsed.saturating_sub(self.arrival), self.idle_step);
        if let Some(choice) = &self.choice {
            (self.snapshot.spade, self.snapshot.mole_heights) = choice.positions(now);
        }
        self.snapshot.whacked_for = self
            .whacked_at
            .map(|whacked_at| now.saturating_duration_since(whacked_at));
        self.snapshot.mouse = self.mouse;
        self.snapshot != old_snapshot
    }
}

impl Choice {
    // where the spade is, and how far up each mole is
    fn positions(&self, now: Instant) -> (f32, [f32; 3]) {
        let elapsed = now.saturating_duration_since(self.moves_at);
        let moved = settle(progress(elapsed, Duration::ZERO, self.move_time));
        let between = |from: f32, to: f32| from * (1.0 - moved) + to * moved;

        let mut spade = self.from.spade;
        let mut heights = self.from.mole_heights;
        for (i, difficulty) in Difficulty::ALL.into_iter().enumerate() {
            let is_selected = difficulty == self.selected;
            if is_selected {
                spade = between(spade, i as f32);
            }
            heights[i] = between(heights[i], if is_selected { 1.0 } else { PEEK });
        }
        (spade, heights)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Overlay = Overlay::Start {
        selected: Difficulty::Medium,
    };
    const TINY_TIME: Duration = Duration::from_millis(1);

    #[test]
    fn it_arrives_then_changes_only_once_per_idle_frame() {
        for (overlay, arrival) in [
            (START, START_ARRIVAL),
            (Overlay::LevelCleared { level: 1 }, CLEARED_ARRIVAL),
            (Overlay::Lost { level: 1, score: 1 }, LOST_ARRIVAL),
        ] {
            let now = Instant::now();
            let mut card = Card::new(overlay, now);

            assert!(card.update(now + arrival / 2));
            assert_eq!(card.snapshot.age, arrival / 2);
            assert!(card.update(now + arrival));
            assert!(!card.update(now + arrival + TINY_TIME), "{overlay:?}");
            assert!(card.update(now + arrival + IDLE_FRAME));
            assert_eq!(card.snapshot.age, arrival);
            assert_eq!(card.snapshot.idle_frame, 1);
        }
    }

    #[test]
    fn surrender_updates_faster_than_the_other_cards_but_at_most_twenty_times_a_second() {
        let now = Instant::now();
        let mut card = Card::new(Overlay::Won { score: 1 }, now);
        let landed = now + WON_ARRIVAL;
        assert!(card.update(landed));
        assert!(!card.update(landed + Duration::from_millis(49)));
        assert!(card.update(landed + Duration::from_millis(80)));
        assert_eq!(card.snapshot.idle_frame, 1);
        assert_eq!(card.snapshot.age, WON_ARRIVAL);
    }

    #[test]
    fn the_selected_mole_comes_up_further_than_the_others_once_the_title_is_in() {
        let now = Instant::now();
        let mut card = Card::new(START, now);

        card.update(now + MOLES_ENTER);
        assert_eq!(card.snapshot.mole_heights, [0.0; 3]);

        card.update(now + START_ARRIVAL);
        assert_eq!(card.snapshot.mole_heights, [PEEK, 1.0, PEEK]);
        assert_eq!(card.snapshot.spade, 1.0);
    }

    #[test]
    fn choosing_moves_the_spade_and_moles_smoothly_even_if_it_is_interrupted() {
        let now = Instant::now() + START_ARRIVAL;
        let mut card = Card::new(START, now - START_ARRIVAL);
        card.update(now);

        card.choose(Difficulty::Hard, now);
        card.update(now + CHOOSE / 2);
        let halfway = card.snapshot;
        assert!(halfway.spade > 1.0 && halfway.spade < 2.0);
        assert!(halfway.mole_heights[2] > PEEK && halfway.mole_heights[2] < 1.0);

        card.choose(Difficulty::Easy, now + CHOOSE / 2);
        card.update(now + CHOOSE / 2);
        assert_eq!(card.snapshot.spade, halfway.spade, "no jump");
        assert_eq!(card.snapshot.mole_heights, halfway.mole_heights);

        card.update(now + CHOOSE * 2);
        assert_eq!(card.snapshot.spade, 0.0);
        assert_eq!(card.snapshot.mole_heights, [1.0, PEEK, PEEK]);
    }

    #[test]
    fn whacking_a_difficulty_brings_its_mole_and_the_spade_together_at_once() {
        let now = Instant::now();
        let mut card = Card::new(START, now);
        card.update(now);

        // even before anything has arrived
        card.whack(Difficulty::Hard, now);

        assert!(card.update(now));
        assert_eq!(card.snapshot.whacked_for, Some(Duration::ZERO));
        assert_eq!(card.snapshot.spade, 2.0);
        assert_eq!(card.snapshot.mole_heights[2], 1.0);
        card.update(now + TINY_TIME);
        assert_eq!(card.snapshot.whacked_for, Some(TINY_TIME));
    }

    #[test]
    fn it_changes_when_the_mouse_moves() {
        let now = Instant::now();
        let mut card = Card::new(START, now);
        card.update(now);

        card.point_at(Some((3, 4).into()));

        assert!(card.update(now));
        assert_eq!(card.snapshot.mouse, Some((3, 4).into()));
        assert!(!card.update(now));
    }

    #[test]
    fn choosing_before_the_moles_are_out_brings_them_out_early() {
        let now = Instant::now();
        let mut card = Card::new(START, now);

        card.choose(Difficulty::Easy, now);
        card.update(now + CHOOSE);

        assert_eq!(card.snapshot.mole_heights, [1.0, PEEK, PEEK]);
    }
}
