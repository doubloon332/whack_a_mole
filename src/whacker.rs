// Whacker - follows the mouse & swings on every click. Hits are decided by the Game at the click, so
// this is only for show.

use crate::animation::{
    IMPACT_FRAME, IMPACT_FRAMES, LIFT_OVERSHOOT, SWING_FALL, SWING_LIFT, SWING_REST, frame_at,
};
use crate::message_format::{Impact, WhackerSnapshot};

use ratatui::layout::{Position, Rect};

use std::time::Instant;

#[derive(Debug, Default)]
pub struct Whacker {
    mouse: Option<Position>, // unknown until the mouse first moves
    swing: Option<Swing>,
    pub snapshot: Option<WhackerSnapshot>, // how it looked at the last update
}

#[derive(Debug, Clone, Copy)]
struct Swing {
    target: Position,
    hit: bool,
    started_at: Instant,
}

impl Whacker {
    pub fn move_to(&mut self, mouse: Position) {
        self.mouse = Some(mouse);
    }

    pub fn mouse(&self) -> Option<Position> {
        self.mouse
    }

    // start a new swing, cutting short any that's still going
    pub fn swing(&mut self, target: Position, hit: bool, now: Instant) {
        self.swing = Some(Swing {
            target,
            hit,
            started_at: now,
        });
    }

    pub fn stop_swing(&mut self) {
        self.swing = None;
    }

    pub fn is_swinging(&self) -> bool {
        self.swing.is_some()
    }

    // work out how it looks now, returning whether that's any different
    pub fn update(&mut self, now: Instant, garden: Rect) -> bool {
        self.swing = self.swing.filter(|swing| !swing.is_over(now));
        let old_snapshot = self.snapshot;
        self.snapshot = self
            .mouse
            .filter(|&mouse| garden.contains(mouse))
            .map(|mouse| match self.swing {
                Some(swing) => swing.snapshot(mouse, now),
                None => WhackerSnapshot {
                    mouse,
                    target: mouse,
                    lift: 1.0,
                    falling: false,
                    impact: None,
                },
            });
        self.snapshot != old_snapshot
    }
}

impl Swing {
    fn is_over(&self, now: Instant) -> bool {
        now - self.started_at >= SWING_FALL + SWING_REST + SWING_LIFT
    }

    fn snapshot(&self, mouse: Position, now: Instant) -> WhackerSnapshot {
        let elapsed = now - self.started_at;
        let since_landing = elapsed.saturating_sub(SWING_FALL);
        let falling = elapsed < SWING_FALL;
        let lifting = since_landing >= SWING_REST;
        let lift = if falling {
            1.0 - elapsed.div_duration_f32(SWING_FALL).powi(2)
        } else {
            ease_up(
                since_landing
                    .saturating_sub(SWING_REST)
                    .div_duration_f32(SWING_LIFT),
            )
        };
        let frame = frame_at(since_landing, IMPACT_FRAME);
        WhackerSnapshot {
            mouse,
            // it's too heavy to move until it's off the ground again
            target: if lifting { mouse } else { self.target },
            lift,
            falling,
            impact: (!falling && frame < IMPACT_FRAMES).then_some(Impact {
                position: self.target,
                hit: self.hit,
                frame,
            }),
        }
    }
}

// 0.0 to 1.0, going a little too far before settling (the usual "ease out back" curve)
fn ease_up(progress: f32) -> f32 {
    let left = progress - 1.0;
    1.0 + (LIFT_OVERSHOOT + 1.0) * left.powi(3) + LIFT_OVERSHOOT * left.powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const GARDEN: Rect = Rect::new(1, 1, 46, 14);
    const SPOT: Position = Position::new(10, 5);
    const TINY_TIME: Duration = Duration::from_millis(1);

    fn whacker_at(mouse: Position, now: Instant) -> Whacker {
        let mut whacker = Whacker::default();
        whacker.move_to(mouse);
        whacker.update(now, GARDEN);
        whacker
    }

    // how the whacker looks some time into a swing
    fn swing_after(hit: bool, elapsed: Duration) -> WhackerSnapshot {
        let now = Instant::now();
        let mut whacker = whacker_at(SPOT, now);
        whacker.swing(SPOT, hit, now);
        whacker.update(now + elapsed, GARDEN);
        whacker.snapshot.unwrap()
    }

    #[test]
    fn hidden_until_the_mouse_moves_in_the_garden_and_after_it_leaves() {
        let now = Instant::now();
        let mut whacker = Whacker::default();
        assert!(!whacker.update(now, GARDEN));
        assert_eq!(whacker.snapshot, None);

        // the Garden's border and beyond, and each of its corners
        for (x, y, shown) in [
            (0, 5, false),
            (1, 1, true),
            (46, 14, true),
            (47, 14, false),
            (10, 15, false),
            (10, 14, true),
            (10, 0, false),
        ] {
            whacker.move_to((x, y).into());
            whacker.update(now, GARDEN);
            assert_eq!(whacker.snapshot.is_some(), shown, "at {x}/{y}");
        }
    }

    #[test]
    fn hides_if_the_garden_shrinks_away_from_the_mouse() {
        let now = Instant::now();
        let mut whacker = whacker_at((40, 5).into(), now);

        assert!(whacker.update(now, Rect::new(1, 1, 20, 14)));

        assert_eq!(whacker.snapshot, None);
    }

    #[test]
    fn follows_the_mouse_and_reports_only_changes() {
        let now = Instant::now();
        let mut whacker = whacker_at((3, 3).into(), now);
        assert!(!whacker.update(now + TINY_TIME, GARDEN), "still");

        whacker.move_to((4, 3).into());
        whacker.move_to(SPOT);

        assert!(whacker.update(now + TINY_TIME, GARDEN));
        let snapshot = whacker.snapshot.unwrap();
        assert_eq!((snapshot.mouse, snapshot.target), (SPOT, SPOT));
        assert_eq!((snapshot.lift, snapshot.impact), (1.0, None));
        assert!(!whacker.update(now + TINY_TIME, GARDEN), "still again");

        whacker.move_to((0, 0).into());
        assert!(whacker.update(now, GARDEN), "left");
        whacker.move_to((0, 1).into());
        assert!(!whacker.update(now, GARDEN), "moving about outside");
    }

    #[test]
    fn a_swing_speeds_up_as_it_falls_then_rests_and_lifts() {
        let falling = swing_after(true, SWING_FALL / 2);
        assert!(falling.falling);
        assert!(falling.lift > 0.5 && falling.lift < 1.0);

        for elapsed in [SWING_FALL, SWING_FALL + SWING_REST - TINY_TIME] {
            let landed = swing_after(true, elapsed);
            assert_eq!((landed.lift, landed.falling), (0.0, false));
        }

        let lifting = swing_after(true, SWING_FALL + SWING_REST + SWING_LIFT / 10);
        assert!(lifting.lift > 0.0 && lifting.lift < 1.0);
        let done = swing_after(true, SWING_FALL + SWING_REST + SWING_LIFT);
        assert_eq!(done.lift, 1.0);
        assert_eq!(done.impact, None);
    }

    #[test]
    fn sparks_or_dust_appear_when_it_lands() {
        for hit in [true, false] {
            assert_eq!(swing_after(hit, SWING_FALL - TINY_TIME).impact, None);
            for frame in [0, 1] {
                let impact = swing_after(hit, SWING_FALL + IMPACT_FRAME * frame).impact;
                let position = SPOT;
                assert_eq!(
                    impact,
                    Some(Impact {
                        position,
                        hit,
                        frame
                    })
                );
            }
        }
    }

    #[test]
    fn nothing_changes_while_it_rests_between_frames() {
        let now = Instant::now();
        let mut whacker = whacker_at(SPOT, now);
        whacker.swing(SPOT, true, now);

        assert!(whacker.update(now + SWING_FALL, GARDEN));
        assert!(!whacker.update(now + SWING_FALL + TINY_TIME, GARDEN));
    }

    #[test]
    fn stays_where_it_landed_until_it_lifts_even_if_the_mouse_moves_on() {
        let now = Instant::now();
        let mut whacker = whacker_at(SPOT, now);
        whacker.swing(SPOT, true, now);
        let next: Position = (30, 8).into();
        whacker.move_to(next);

        whacker.update(now + SWING_FALL, GARDEN);
        let landed = whacker.snapshot.unwrap();
        assert_eq!((landed.mouse, landed.target), (next, SPOT));

        whacker.update(now + SWING_FALL + SWING_REST, GARDEN);
        assert_eq!(whacker.snapshot.unwrap().target, next);
    }

    #[test]
    fn a_click_in_the_middle_of_a_swing_starts_a_new_one_at_once() {
        let now = Instant::now();
        let next: Position = (30, 8).into();
        for elapsed in [SWING_FALL / 2, SWING_FALL, SWING_FALL + SWING_REST] {
            let mut whacker = whacker_at(SPOT, now);
            whacker.swing(SPOT, true, now);
            whacker.update(now + elapsed, GARDEN);

            let click = now + elapsed;
            whacker.swing(next, false, click);

            whacker.update(click + SWING_FALL / 2, GARDEN);
            let snapshot = whacker.snapshot.unwrap();
            assert!(snapshot.falling);
            assert_eq!(snapshot.target, next);
            whacker.update(click + SWING_FALL, GARDEN);
            let impact = Impact {
                position: next,
                hit: false,
                frame: 0,
            };
            assert_eq!(whacker.snapshot.unwrap().impact, Some(impact));
        }
    }
}
