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
pub const FIRST_STAR_FRAME: u32 = 3; // once the sparks have cleared
pub const STAR_TURN: f32 = 0.08; // how far around the mole's head they go each frame
pub const STARS: [Color; 2] = [Color::Indexed(226), Color::Indexed(51)];
pub const POINTS: Color = Color::Indexed(118);
