// WhiteFlag - the last mole's surrender on the winning card: how it waves its flag, and drawing it.
// Everything follows from how long it has been waving, so the drawing never needs a clock. Like the
// spade, it's drawn in square pixels, two to a cell using half blocks.

use crate::animation::{
    BREATHER, CLAWS, CLOTH_LAG, FLAG, FLAG_FOLD, FLAG_KNOB, FLAG_POLE, FLAG_SHADE, INJURED_FUR,
    PAW, REST_LEAN, WAVE, WAVE_LEAN, WAVE_SWING, WAVES,
};
use crate::scenery::Scene;

use ratatui::layout::{Position, Rect};

use std::f32::consts::TAU;
use std::time::Duration;

const CLOTH_STEPS: u32 = 24;
const FOLDS: f32 = 1.1; // ripples along the cloth at any one time
const RIPPLE: Duration = Duration::from_millis(667); // between one & the next
const GUST: Duration = Duration::from_millis(1900); // the same for the breeze

type Point = (f32, f32);

fn between((x, y): Point, (to_x, to_y): Point, part: f32) -> Point {
    (x + (to_x - x) * part, y + (to_y - y) * part)
}

// 0.0 to 1.0, starting & ending gently
fn ease(part: f32) -> f32 {
    let part = part.clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

// ---- Timing ----

// how many seconds into something that repeats it is, worked out before it's a float, which would get
// too coarse to be smooth if the card was left up for hours
fn seconds_into(time: Duration, period: Duration) -> f32 {
    Duration::from_nanos((time.as_nanos() % period.as_nanos()) as u64).as_secs_f32()
}

// how far round a cycle it is, in radians
fn angle(time: Duration, period: Duration) -> f32 {
    TAU * seconds_into(time, period) / period.as_secs_f32()
}

// how hard the mole's trying, from 0.0 during a breather to 1.0 in the middle of its waves
fn effort(time: Duration) -> f32 {
    let waving = WAVE * WAVES;
    let seconds = seconds_into(time, waving + BREATHER);
    ease(seconds / 0.4) * ease((waving.as_secs_f32() - seconds) / 0.5 + 0.3)
}

// which side of a wave it's on, from -1.0 for the far left to 1.0 for the far right
fn swing(time: Duration) -> f32 {
    let seconds = seconds_into(time, WAVE * WAVES + BREATHER);
    effort(time) * (TAU * seconds / WAVE.as_secs_f32()).sin()
}

// how far the pole leans from upright, in degrees, positive to the right
fn lean(time: Duration) -> f32 {
    REST_LEAN + (WAVE_LEAN - REST_LEAN) * effort(time) + WAVE_SWING * swing(time)
}

// how fast the pole is moving, where 1.0 is the middle of a full wave to the right
fn speed(time: Duration) -> f32 {
    const MOMENT: Duration = Duration::from_millis(10);
    let turn = lean(time + MOMENT) - lean(time.saturating_sub(MOMENT));
    let fastest = WAVE_SWING * TAU / WAVE.as_secs_f32();
    turn / (2.0 * MOMENT.as_secs_f32()) / fastest
}

// ---- The flag ----

// its measurements, in pixels
#[derive(Debug, Clone, Copy)]
pub struct WhiteFlag {
    pole: f32,  // from the paw to the tip
    hoist: f32, // the side of the cloth that's tied to the pole
    fly: f32,   // how far it streams out
}

// a strip of the cloth from top to bottom
struct Strip {
    top: Point,
    bottom: Point,
    fold: f32, // -1.0 at the bottom of a fold to 1.0 at the top of one
}

impl WhiteFlag {
    // a flag to suit a mole's height, on a pole long enough to wave it over the mole's head
    pub fn new(mole_height: u16) -> Self {
        let hoist = (mole_height / 2).max(2);
        Self {
            pole: f32::from(mole_height + hoist + 2),
            hoist: hoist.into(),
            fly: f32::from(mole_height / 2 + 3),
        }
    }

    // with its pole cut down to fit in some rows above the paw, if it needs to be
    pub fn fitted(self, rows: u16) -> Self {
        Self {
            pole: self.pole.min(f32::from(2 * rows)),
            ..self
        }
    }

    // the rows it takes up above the paw, including half a row of air at the top, as it's held by the
    // middle of the paw
    pub fn rows(self) -> u16 {
        (self.pole / 2.0).ceil() as u16
    }

    // The flag, and the arm reaching out to it from the middle of a hole's opening. It's lifted out of
    // the hole from 0.0 to 1.0 before the waving starts. The cloth never goes in front of the face.
    pub fn draw(self, scene: &mut Scene, opening: Position, face: Rect, lift: f32, time: Duration) {
        let mole_height = (2.0 * (self.fly - 3.0)) as i32;
        let base = i32::from(opening.y);
        let wrist = i32::from(opening.x) + mole_height / 2 + 2;
        let hand = wrist + (1.0 + swing(time)).round() as i32;
        let grip = (hand as f32 + 0.5, 2.0 * base as f32 + 1.0);
        let lifted = Self {
            pole: self.pole * lift,
            ..self
        };

        lifted.draw_cloth(scene, grip, face, time);
        lifted.draw_pole(scene, grip, time);

        // one small paw along the rim, with its claws curled over the pole
        let elbow = i32::from(opening.x) + (mole_height / 4 - 1).max(1);
        scene.put(elbow, base, '╰', INJURED_FUR);
        for x in elbow + 1..hand - 1 {
            scene.put(x, base, '─', INJURED_FUR);
        }
        scene.put(hand - 1, base, '(', INJURED_FUR);
        scene.clear(hand, base, PAW);
        scene.put(hand, base, '≡', CLAWS);
        scene.put(hand + 1, base, ')', INJURED_FUR);
    }

    // The cloth from the pole to its loose end. It streams out behind the pole, and each part follows a
    // little later than the one before, so it whips round when the pole turns back. Without a wave to
    // hold it up, it hangs in what breeze there is.
    fn cloth(self, grip: Point, time: Duration) -> Vec<Strip> {
        let (sin, cos) = lean(time).to_radians().sin_cos();
        let tied = |along: f32| (grip.0 + sin * along, grip.1 - cos * along);
        // it starts just below the knob
        let (mut top, mut bottom) = (tied(self.pole - 1.0), tied(self.pole - 1.0 - self.hoist));
        let breeze = 0.55 + 0.17 * angle(time, GUST).sin();
        let step = self.fly / CLOTH_STEPS as f32;

        let mut strips = vec![];
        for i in 0..=CLOTH_STEPS {
            let out = i as f32 / CLOTH_STEPS as f32;
            let pull = (-1.3 * speed(time.saturating_sub(WAVE.mul_f32(CLOTH_LAG * out)))).tanh();
            let across = pull + breeze * (1.0 - pull.abs());
            let sag = 0.12 + 0.63 * (1.0 - across.abs());
            let ripple = TAU * FOLDS * out - angle(time, RIPPLE);
            let swell = 0.6 * out.sqrt() * (0.25 + 0.75 * pull.abs());
            strips.push(Strip {
                top,
                bottom,
                fold: (ripple + 0.8).sin() * (0.4 + 0.6 * pull.abs()),
            });
            // it bunches up as it turns over, instead of dropping its full length
            let step = step * across.hypot(sag).min(1.0);
            let slope = sag.atan2(across) + swell * ripple.sin();
            let (down, along) = (slope.sin() * step, slope.cos() * step);
            top = (top.0 + along, top.1 + down);
            bottom = (bottom.0 + along, bottom.1 + down);
        }
        strips
    }

    fn draw_cloth(self, scene: &mut Scene, grip: Point, face: Rect, time: Duration) {
        // close enough together to leave no gaps
        let across = (self.fly / CLOTH_STEPS as f32 * 2.5).ceil() as u32;
        let down = (self.hoist * 2.5).ceil() as u32;
        for pair in self.cloth(grip, time).windows(2) {
            let [from, to] = pair else { continue };
            let color = match from.fold {
                ..-0.65 => FLAG_SHADE,
                ..-0.2 => FLAG_FOLD,
                _ => FLAG,
            };
            for i in 0..across {
                let part = i as f32 / across as f32;
                let top = between(from.top, to.top, part);
                let bottom = between(from.bottom, to.bottom, part);
                for j in 0..down {
                    let (x, y) = between(top, bottom, j as f32 / down as f32);
                    let cell = Position::new(x as u16, (y / 2.0) as u16);
                    // while it's being lifted, whatever is still down the hole is out of sight
                    if y < grip.1 - 1.0 && !face.contains(cell) {
                        scene.pixel(x.floor() as i32, y.floor() as i32, color);
                    }
                }
            }
        }
    }

    // with a knob on each end, the lower one sticking out below the paw
    fn draw_pole(self, scene: &mut Scene, grip: Point, time: Duration) {
        let lean = lean(time).to_radians();
        let tip = (grip.1 - self.pole * lean.cos()).round() as i32;
        let end = grip.1 as i32 + 1;
        for y in tip..=end {
            let x = grip.0 + (grip.1 - 0.5 - y as f32) * lean.tan();
            let is_end = y == tip || y == end;
            let color = if is_end { FLAG_KNOB } else { FLAG_POLE };
            scene.pixel(x.floor() as i32, y, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WAVE_FRAME;

    #[test]
    fn it_waves_just_the_same_after_being_left_for_weeks() {
        let phrase = WAVE * WAVES + BREATHER;
        let frames = phrase.div_duration_f32(WAVE_FRAME) as u32;
        for time in (0..frames).map(|frame| phrase + WAVE_FRAME * frame) {
            let much_later = time + phrase * 200_000;
            assert!((lean(time) - lean(much_later)).abs() < 0.01, "{time:?}");
            assert!((speed(time) - speed(much_later)).abs() < 0.01, "{time:?}");
        }
    }
}
