// WhackerDisplay - draws the whacker: Bob's garden spade, which he swings flat side down

use crate::animation::{
    AIM, AIM_CROSS, BLADE, BLADE_EDGE, BLADE_SHINE, DUST, GRIP, RAISED_ANGLE, SHAFT, SPARK, TRAIL,
};
use crate::message_format::{Impact, WhackerSnapshot};

use ratatui::{
    buffer::Buffer,
    layout::{Position, Rect},
    style::Color,
};

use std::f32::consts::TAU;

// The spade is drawn in square pixels, two to a cell using half blocks, so that it can turn smoothly.
// These measurements are its size in pixels over a hole HOLE_WIDTH columns wide. It's scaled to suit
// the holes on screen. Lengths are measured from the hand, along the shaft.
const HOLE_WIDTH: f32 = 13.0;
const SCALES: [f32; 2] = [0.55, 2.5]; // smallest & largest
const GRIP_LENGTH: f32 = 1.0;
const GRIP_RADIUS: f32 = 1.0;
const SHAFT_RADIUS: f32 = 0.4;
const MIN_SHAFT_RADIUS: f32 = 0.5; // in real pixels, so it never vanishes
const BLADE_START: f32 = 4.0;
const BLADE_TIP: f32 = 7.8; // where it starts to curve in
const TIP_CURVE: f32 = 0.45; // how sharply
const BLADE_END: f32 = 9.6;
const BLADE_RADIUS: f32 = 2.0;
const BLADE_BEVEL: f32 = 0.8;
const BLADE_MIDDLE: f32 = (BLADE_START + BLADE_END) / 2.0; // the part that lands on the target

const SPARKS: u32 = 8; // or puffs of dust, spaced out around the blade

struct Spade {
    hand: (f32, f32), // in pixels
    scale: f32,
    angle: f32,         // in radians, up from lying flat to the left of the hand
    trail: Option<f32>, // the angle it's falling from
}

impl Spade {
    fn new(whacker: &WhackerSnapshot, scale: f32) -> Self {
        let raised = RAISED_ANGLE.to_radians();
        let (x, y) = (f32::from(whacker.target.x), f32::from(whacker.target.y));
        Self {
            // from the middle of the target cell
            hand: (x + 0.5 + BLADE_MIDDLE * scale, 2.0 * y + 1.0),
            scale,
            angle: raised * whacker.lift,
            trail: whacker.falling.then_some(raised),
        }
    }

    // cells the spade could reach from any angle
    fn reach(&self, garden: Rect) -> Rect {
        let length = BLADE_END * self.scale;
        let left = (self.hand.0 - length).max(0.0) as u16;
        let right = (self.hand.0 + length).ceil() as u16;
        let top = ((self.hand.1 - length) / 2.0).max(0.0) as u16;
        let bottom = ((self.hand.1 + length) / 2.0).ceil() as u16;
        Rect::new(left, top, right - left, bottom - top).intersection(garden)
    }

    fn color_at(&self, x: f32, y: f32) -> Option<Color> {
        let (left, up) = (self.hand.0 - x, self.hand.1 - y);
        let (sin, cos) = self.angle.sin_cos();
        let along = (left * cos + up * sin) / self.scale;
        let across = (up * cos - left * sin) / self.scale;
        self.part_color(along, across).or_else(|| {
            let distance = left.hypot(up) / self.scale;
            let swept = self.angle..self.trail?;
            let in_trail =
                (BLADE_MIDDLE..BLADE_END).contains(&distance) && swept.contains(&up.atan2(left));
            in_trail.then_some(TRAIL)
        })
    }

    fn part_color(&self, along: f32, across: f32) -> Option<Color> {
        let from_middle = across.abs();
        if (-GRIP_LENGTH..GRIP_LENGTH).contains(&along) {
            return (from_middle < GRIP_RADIUS).then_some(GRIP);
        }
        if (GRIP_LENGTH..BLADE_START).contains(&along) {
            let radius = SHAFT_RADIUS.max(MIN_SHAFT_RADIUS / self.scale);
            return (from_middle <= radius).then_some(SHAFT);
        }
        if !(BLADE_START..BLADE_END).contains(&along) {
            return None;
        }
        let radius = BLADE_RADIUS - TIP_CURVE * (along - BLADE_TIP).max(0.0).powi(2);
        if from_middle >= radius {
            None
        } else if across < BLADE_BEVEL - radius || along < BLADE_START + BLADE_BEVEL {
            Some(BLADE_EDGE)
        } else if (0.2..1.0).contains(&across) {
            Some(BLADE_SHINE)
        } else {
            Some(BLADE)
        }
    }
}

// draw the whacker at a size that suits the holes, cutting it off at the edges of the Garden
pub fn draw(buf: &mut Buffer, garden: Rect, whacker: &WhackerSnapshot, hole_width: u16) {
    let [smallest, largest] = SCALES;
    let scale = (f32::from(hole_width) / HOLE_WIDTH).clamp(smallest, largest);

    draw_aim(buf, garden, whacker.mouse);
    if let Some(impact) = whacker.impact {
        draw_impact(buf, garden, impact, scale);
    }
    draw_spade(buf, garden, &Spade::new(whacker, scale));
}

// draw the spade on its own, stuck in the ground or being waved about; the hand is in pixels, and the
// angle in degrees up from lying flat to the left of it
pub fn draw_posed(buf: &mut Buffer, garden: Rect, hand: (f32, f32), scale: f32, angle: f32) {
    let spade = Spade {
        hand,
        scale,
        angle: angle.to_radians(),
        trail: None,
    };
    draw_spade(buf, garden, &spade);
}

// mark the exact spot a click would land on, without hiding what's there
pub fn draw_aim(buf: &mut Buffer, garden: Rect, mouse: Position) {
    if garden.contains(mouse) {
        let cell = &mut buf[mouse];
        cell.set_bg(AIM).set_fg(AIM_CROSS);
        if cell.symbol() == " " {
            cell.set_char('+');
        }
    }
}

fn draw_spade(buf: &mut Buffer, garden: Rect, spade: &Spade) {
    for position in spade.reach(garden).positions() {
        let (x, y) = (f32::from(position.x) + 0.5, 2.0 * f32::from(position.y));
        // the aiming mark doesn't show through, but a lawn or the night does
        let behind = match buf[position].bg {
            AIM => Color::Reset,
            color => color,
        };
        let (symbol, fg, bg) = match (spade.color_at(x, y + 0.5), spade.color_at(x, y + 1.5)) {
            (Some(top), Some(bottom)) => ('▀', top, bottom),
            (Some(top), None) => ('▀', top, behind),
            (None, Some(bottom)) => ('▄', bottom, behind),
            (None, None) => continue,
        };
        buf[position].set_char(symbol).set_fg(fg).set_bg(bg);
    }
}

// a ring of sparks or dust flying out from under the blade
fn draw_impact(buf: &mut Buffer, garden: Rect, impact: Impact, scale: f32) {
    let (symbols, color) = if impact.hit {
        (['*', '*', '+', '.'], SPARK)
    } else {
        (['▒', '░', '░', '.'], DUST)
    };
    let symbol = symbols[(impact.frame as usize).min(symbols.len() - 1)];
    let spread = 1.5 + impact.frame as f32 * scale;
    let blade_length = (BLADE_END - BLADE_START) / 2.0 * scale;
    let radius = (blade_length + spread, (BLADE_RADIUS * scale + spread) / 2.0);
    for spark in 0..SPARKS {
        let turn = (spark as f32 + 0.5) / SPARKS as f32;
        draw_around(buf, garden, impact.position, radius, turn, symbol, color);
    }
}

// draw a character part of the way around an ellipse, unless it's outside the Garden; a turn of 0.0 is
// on the right & they go clockwise
pub fn draw_around(
    buf: &mut Buffer,
    garden: Rect,
    center: Position,
    radius: (f32, f32),
    turn: f32,
    symbol: char,
    color: Color,
) {
    let (sin, cos) = (turn * TAU).sin_cos();
    let x = (f32::from(center.x) + radius.0 * cos).round();
    let y = (f32::from(center.y) + radius.1 * sin).round();
    if x >= 0.0 && y >= 0.0 && garden.contains((x as u16, y as u16).into()) {
        buf[(x as u16, y as u16)]
            .set_char(symbol)
            .set_fg(color)
            .set_bg(Color::Reset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::IMPACT_FRAMES;

    const GARDEN: Rect = Rect::new(20, 10, 46, 14);
    const MIDDLE: Position = Position::new(43, 17);
    const HOLE_WIDTHS: [u16; 6] = [1, 5, 7, 13, 21, 35];

    fn raised(mouse: Position) -> WhackerSnapshot {
        WhackerSnapshot {
            mouse,
            target: mouse,
            lift: 1.0,
            falling: false,
            impact: None,
        }
    }

    fn landed(mouse: Position, hit: bool, frame: u32) -> WhackerSnapshot {
        WhackerSnapshot {
            lift: 0.0,
            impact: Some(Impact {
                position: mouse,
                hit,
                frame,
            }),
            ..raised(mouse)
        }
    }

    fn drawn(garden: Rect, whacker: &WhackerSnapshot, hole_width: u16) -> Buffer {
        let mut buf = Buffer::empty(Rect::new(0, 0, 90, 40));
        draw(&mut buf, garden, whacker, hole_width);
        buf
    }

    // cells the whacker is drawn on
    fn covered(buf: &Buffer) -> Vec<Position> {
        let blank = Buffer::empty(buf.area);
        let changes = blank.diff(buf);
        changes.iter().map(|&(x, y, _)| (x, y).into()).collect()
    }

    #[test]
    fn the_spot_under_the_mouse_is_marked_and_kept_clear_while_the_spade_is_raised() {
        for width in HOLE_WIDTHS {
            let mut buf = Buffer::empty(GARDEN);
            buf[MIDDLE].set_char('^');

            draw(&mut buf, GARDEN, &raised(MIDDLE), width);

            assert_eq!((buf[MIDDLE].symbol(), buf[MIDDLE].bg), ("^", AIM));
            let left_or_below = |p: &Position| p.x <= MIDDLE.x || p.y > MIDDLE.y + 1;
            let in_the_way: Vec<_> = covered(&buf)
                .into_iter()
                .filter(|p| *p != MIDDLE && left_or_below(p))
                .collect();
            assert!(in_the_way.is_empty(), "{width}: {in_the_way:?}");
        }
    }

    #[test]
    fn the_spade_lands_on_the_target_even_if_the_mouse_has_moved_on() {
        for width in HOLE_WIDTHS {
            let mut whacker = landed(MIDDLE, true, 0);
            whacker.mouse = (22, 11).into();

            let buf = drawn(GARDEN, &whacker, width);

            assert!(["▀", "▄"].contains(&buf[MIDDLE].symbol()), "{width}");
            assert_eq!(buf[whacker.mouse].bg, AIM);
        }
    }

    #[test]
    fn it_grows_with_the_holes() {
        let sizes = [7, 13, 21, 35].map(|w| covered(&drawn(GARDEN, &raised(MIDDLE), w)).len());

        assert!(sizes.is_sorted_by(|a, b| a < b), "{sizes:?}");
    }

    #[test]
    fn it_is_cut_off_cleanly_at_every_edge() {
        let everywhere = Rect::new(0, 0, 90, 40);
        let blank = Buffer::empty(everywhere);
        let on_an_edge = |p: &Position| {
            [GARDEN.left(), GARDEN.right() - 1].contains(&p.x)
                || [GARDEN.top(), GARDEN.bottom() - 1].contains(&p.y)
        };
        for width in HOLE_WIDTHS {
            for mouse in GARDEN.positions().filter(on_an_edge) {
                for lift in [0.0, 0.5, 1.0, 1.1] {
                    let mut whacker = landed(mouse, true, 1);
                    whacker.lift = lift;
                    whacker.falling = lift == 0.5;

                    let clipped = drawn(GARDEN, &whacker, width);
                    let whole = drawn(everywhere, &whacker, width);

                    let mut expected = blank.clone();
                    for position in GARDEN.positions() {
                        expected[position] = whole[position].clone();
                    }
                    assert!(clipped == expected, "{whacker:?} over {width}");
                }
            }
        }
    }

    #[test]
    fn every_moment_of_a_swing_looks_different() {
        let falling = WhackerSnapshot {
            lift: 0.6,
            falling: true,
            ..raised(MIDDLE)
        };
        let lifting = WhackerSnapshot {
            lift: 0.6,
            ..raised(MIDDLE)
        };
        let mut moments = vec![raised(MIDDLE), falling, lifting];
        for hit in [true, false] {
            moments.extend((0..IMPACT_FRAMES).map(|frame| landed(MIDDLE, hit, frame)));
        }

        for width in [7, 13, 21, 35] {
            let pictures: Vec<_> = moments.iter().map(|m| drawn(GARDEN, m, width)).collect();
            for (i, picture) in pictures.iter().enumerate() {
                assert!(!pictures[..i].contains(picture), "{:?}", moments[i]);
            }
        }
    }

    #[test]
    fn a_tiny_garden_does_not_crash_it() {
        for (width, height) in [(1, 1), (3, 1), (1, 5)] {
            let garden = Rect::new(0, 0, width, height);
            for mouse in garden.positions() {
                drawn(garden, &landed(mouse, false, 2), 1);
            }
        }
    }
}
