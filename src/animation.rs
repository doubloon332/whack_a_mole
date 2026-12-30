// Animation settings - every timing & color for the whacker and the moles' reactions, in one place

use ratatui::style::Color;

use std::time::Duration;

// which frame of an animation is showing
pub fn frame_at(elapsed: Duration, frame_length: Duration) -> u32 {
    (elapsed.as_nanos() / frame_length.as_nanos()) as u32
}

// the swing: quick on the way down, a heavy pause on the ground, then a slower lift
pub const SWING_FALL: Duration = Duration::from_millis(40);
pub const SWING_REST: Duration = Duration::from_millis(90);
pub const SWING_LIFT: Duration = Duration::from_millis(190);
pub const LIFT_OVERSHOOT: f32 = 1.7; // how far the lift goes past its resting place, 0.0 for none

// sparks or dust thrown up where the whacker lands
pub const IMPACT_FRAME: Duration = Duration::from_millis(40);
pub const IMPACT_FRAMES: u32 = 4;

// a mole that survives a hit winces for this long, but carries on moving as usual
pub const WINCE: Duration = Duration::from_millis(350);

// a whacked mole is stunned for the first part of its reaction, then drops into its hole
pub const WHACKED_FRAME: Duration = Duration::from_millis(50);
pub const WHACKED_FRAMES: u32 = 10;
pub const STUNNED_PART: f32 = 0.6;

// a saucepan knocked off a mole's head, tumbling away until it drops out of sight
pub const SAUCEPAN_FRAME: Duration = Duration::from_millis(40);
pub const SAUCEPAN_FRAMES: u32 = 13;
pub const SAUCEPAN_TURNS: f32 = 1.25;
// how far away it goes, in widths of a hole; at 1.0 it lands on the next mole & hides its face
pub const SAUCEPAN_DISTANCE: f32 = 0.7;
pub const CLANG: &str = "CLANG!";
pub const CLANG_COLOR: Color = Color::Indexed(231);

// A mole on its last pop-up has packed a suitcase, which flashes between two colors in step with the
// mole's eyes. Keep each at 170ms or more: flashing over 3 times a second can cause seizures.
pub const LEAVING_FRAME: Duration = Duration::from_millis(250);
pub const LEAVING_EYES: [Color; 2] = [Color::Indexed(197), Color::Indexed(231)];
pub const SUITCASE: [Color; 2] = [Color::Indexed(33), Color::Indexed(231)];
pub const SUITCASE_STRAP: [Color; 2] = [Color::Indexed(226), Color::Indexed(33)];
pub const SUITCASE_HANDLE: Color = Color::Indexed(117);

// the spade; its angles are in degrees up from lying flat
pub const RAISED_ANGLE: f32 = 68.0;
pub const BLADE: Color = Color::Indexed(252);
pub const BLADE_SHINE: Color = Color::Indexed(231);
pub const BLADE_EDGE: Color = Color::Indexed(245);
pub const SHAFT: Color = Color::Indexed(137);
pub const GRIP: Color = Color::Indexed(160);
pub const TRAIL: Color = Color::Indexed(239);

// where the hit will land: the exact spot, and the hole it's over
pub const AIM: Color = Color::Indexed(196);
pub const AIM_CROSS: Color = Color::Indexed(231);
pub const AIMED_GRASS: Color = Color::Indexed(194);
pub const AIMED_DIRT: Color = Color::Indexed(223);

// what a landing throws up
pub const SPARK: Color = Color::Indexed(226);
pub const DUST: Color = Color::Indexed(180);

// moles
pub const WINCING_FUR: Color = Color::Indexed(203);
pub const WINCING_FACE: Color = Color::Indexed(231);
pub const INJURED_FUR: Color = Color::Indexed(179);
pub const BLACK_EYE: Color = Color::Indexed(135);
pub const WHACKED_FUR: Color = Color::Indexed(248);
pub const WHACKED_FACE: Color = Color::Indexed(231);
pub const NUM_STARS: u32 = 4;
pub const FIRST_STAR_FRAME: u32 = 3; // as the last sparks fade
pub const STAR_TURN: f32 = 0.08; // how far around the mole's head they go each frame
pub const STARS: [Color; 2] = [Color::Indexed(226), Color::Indexed(51)];
pub const POINTS: Color = Color::Indexed(118);

// ---- The start screen & the cards ----

// how much of one part of a card's arrival is done, from 0.0 to 1.0
pub fn progress(age: Duration, start: Duration, length: Duration) -> f32 {
    age.saturating_sub(start).div_duration_f32(length).min(1.0)
}

// 0.0 to 1.0, going a little too far before settling
pub fn spring(progress: f32) -> f32 {
    let left = progress - 1.0;
    1.0 + (LIFT_OVERSHOOT + 1.0) * left.powi(3) + LIFT_OVERSHOOT * left.powi(2)
}

// 0.0 to 1.0, slowing down towards the end
pub fn settle(progress: f32) -> f32 {
    1.0 - (1.0 - progress).powi(3)
}

// one step of what a card does while it waits
pub const IDLE_FRAME: Duration = Duration::from_millis(300);

// start screen: the title comes up a letter at a time, then the moles do & the spade glides in
pub const LETTER_GAP: Duration = Duration::from_millis(55);
pub const LETTER_RISE: Duration = Duration::from_millis(280);
pub const MOLES_ENTER: Duration = Duration::from_millis(700);
pub const START_ARRIVAL: Duration = Duration::from_millis(1100);
pub const CHOOSE: Duration = Duration::from_millis(220); // for the spade to reach another mole
pub const SPADE_ENTRY: f32 = 3.5; // where it comes in from; the difficulties are at 0.0 to 2.0
pub const PEEK: f32 = 0.5; // how far up the moles that aren't selected are
// from the click on a difficulty to the start of level 1, while its mole is whacked
pub const START_DELAY: Duration = Duration::from_millis(550);

pub const SIGN_FALL: Duration = Duration::from_millis(180); // into place, on a card Bob's pleased with

// level cleared: the last mole is whacked, the sign goes in, then a flower grows from its hole
pub const LAST_SWING: Duration = Duration::from_millis(250);
pub const CLEARED_SIGN: Duration = Duration::from_millis(650);
pub const CLEARED_FLOWER: Duration = Duration::from_millis(850);
pub const FLOWER_GROWTH: Duration = Duration::from_millis(550);
pub const CLEARED_ARRIVAL: Duration = Duration::from_millis(1400);

// won: the lawn is mown, the sign goes in, the score counts up & the last mole surrenders
pub const MOW: Duration = Duration::from_millis(1000);
pub const WON_SIGN: Duration = Duration::from_millis(1000);
pub const COUNT_UP: Duration = Duration::from_millis(700);
pub const WON_FLOWERS: Duration = Duration::from_millis(1250);
pub const SURRENDER: Duration = Duration::from_millis(1750);
pub const SURRENDER_RISE: Duration = Duration::from_millis(400);
pub const FLAG_LIFT: Duration = Duration::from_millis(450);
pub const WON_ARRIVAL: Duration = SURRENDER
    .saturating_add(SURRENDER_RISE)
    .saturating_add(FLAG_LIFT);

// the mole waves its flag a few times, has a breather with it hanging, and starts again
pub const WAVE_FRAME: Duration = Duration::from_millis(50); // how often the picture changes
pub const WAVE: Duration = Duration::from_millis(1500); // there & back
pub const WAVES: u32 = 4;
pub const BREATHER: Duration = Duration::from_millis(2500);
pub const WAVE_LEAN: f32 = -7.0; // the middle of a wave, in degrees to the right of upright
pub const WAVE_SWING: f32 = 19.0; // how far it goes either side of that; any more hides an eye
pub const REST_LEAN: f32 = -4.0; // while it has a breather
pub const CLOTH_LAG: f32 = 0.2; // how long the flag's loose end takes to follow the pole, in waves
pub const SURRENDER_BLINK: u32 = 100; // frames between blinks
pub const BLINK_FRAMES: u32 = 2;

// lost: night falls, eyes open in the dark, then the moles come up with a sign of their own
pub const NIGHTFALL: Duration = Duration::from_millis(700);
pub const FIRST_EYES: Duration = Duration::from_millis(500);
pub const EYES_GAP: Duration = Duration::from_millis(70);
pub const LOST_SIGN: Duration = Duration::from_millis(1400);
pub const SIGN_PUSH: Duration = Duration::from_millis(600);
pub const LOST_ARRIVAL: Duration = Duration::from_millis(2100);
pub const SPADE_WAVE: [f32; 2] = [80.0, 100.0]; // the angles it's waved between

// signs, painted on wood
pub const WOOD: Color = Color::Indexed(94);
pub const WOOD_LIGHT: Color = Color::Indexed(136);
pub const WOOD_DARK: Color = Color::Indexed(58);
pub const OLD_WOOD: Color = Color::Indexed(238); // the difficulties that aren't selected
pub const OLD_WOOD_LIGHT: Color = Color::Indexed(241);
pub const OLD_WOOD_DARK: Color = Color::Indexed(236);
pub const PAINT: Color = Color::Indexed(230);
pub const OLD_PAINT: Color = Color::Indexed(250);
pub const CLEARED_PAINT: Color = Color::Indexed(157);
pub const WON_PAINT: Color = Color::Indexed(226);
pub const LOST_PAINT: Color = Color::Indexed(217);

// flowers
pub const STEM: Color = Color::Indexed(40);
pub const POLLEN: Color = Color::Indexed(226);
pub const PETALS: [Color; 4] = [
    Color::Indexed(205),
    Color::Indexed(231),
    Color::Indexed(209),
    Color::Indexed(147),
];

// the mown lawn, the mower & the white flag
pub const STRIPES: [Color; 2] = [Color::Indexed(22), Color::Indexed(28)];
pub const FLAG: Color = Color::Indexed(231);
pub const FLAG_FOLD: Color = Color::Indexed(253); // where the cloth starts to turn away
pub const FLAG_SHADE: Color = Color::Indexed(249); // the bottom of a fold
pub const FLAG_POLE: Color = Color::Indexed(222);
pub const FLAG_KNOB: Color = Color::Indexed(214);
pub const CLAWS: Color = Color::Indexed(224);
pub const PAW: Color = Color::Indexed(94);

// the garden at night
pub const NIGHT: Color = Color::Indexed(17);
pub const MOON: Color = Color::Indexed(230);
pub const EYES: Color = Color::Indexed(226);
pub const SNORE: Color = Color::Indexed(117);
