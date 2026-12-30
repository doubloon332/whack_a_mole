// draws the start screen, and the cards shown over the garden while the game waits for the player:
//
// - Start: each difficulty is a mole, and Bob's spade hangs over the one that's selected
// - Level cleared: the last mole is whacked & a flower grows from its hole, one for each level so far
// - Won: the lawn is mown and the last mole gives up
// - Lost: night falls, and the moles put up a sign of their own

use crate::animation::{
    BLADE_EDGE, BLINK_FRAMES, CLEARED_FLOWER, CLEARED_PAINT, CLEARED_SIGN, COUNT_UP, DUST, EYES,
    EYES_GAP, FIRST_EYES, FLAG_LIFT, FLOWER_GROWTH, GRIP, IDLE_FRAME, IMPACT_FRAME, IMPACT_FRAMES,
    LAST_SWING, LETTER_GAP, LETTER_RISE, LOST_PAINT, LOST_SIGN, MOON, MOW, NIGHT, NIGHTFALL,
    OLD_PAINT, OLD_WOOD, OLD_WOOD_DARK, OLD_WOOD_LIGHT, PAINT, SAUCEPAN_FRAME, SAUCEPAN_FRAMES,
    SHAFT, SIGN_FALL, SIGN_PUSH, SPADE_WAVE, START_ARRIVAL, STRIPES, STUNNED_PART, SURRENDER,
    SURRENDER_BLINK, SURRENDER_RISE, SWING_FALL, SWING_LIFT, SWING_REST, WAVE_FRAME, WHACKED_FRAME,
    WHACKED_FRAMES, WON_ARRIVAL, WON_FLOWERS, WON_PAINT, WON_SIGN, frame_at, progress, settle,
    spring,
};
use crate::config::{Difficulty, NUM_LEVELS};
use crate::game_display::{self, DIRT, FACE, FUR, GRASS, GameDisplay};
use crate::message_format::{
    BoardSnapshot, CardSnapshot, HoleSnapshot, Impact, MoleLook, Overlay, WhackerSnapshot,
};
use crate::scenery::{
    Posts, Scene, Sign, TITLE, TITLE_O, Wood, draw_flower, draw_plank, draw_soil,
};
use crate::whacker_display;
use crate::white_flag::WhiteFlag;

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};

use std::iter;
use std::time::Duration;

// draw a card inside the garden, or the start screen over everything, returning where each difficulty
// was drawn, in the order of Difficulty::ALL, or nothing for a card without a choice to make
pub fn draw(
    buf: &mut Buffer,
    screen: Rect,
    garden: Rect,
    overlay: &Overlay,
    card: &CardSnapshot,
) -> Vec<Rect> {
    match *overlay {
        Overlay::Start { selected } => {
            let choices = draw_start(&mut Scene::new(buf, screen), selected, card);
            if let Some(mouse) = card.mouse {
                whacker_display::draw_aim(buf, screen, mouse);
            }
            return choices;
        }
        Overlay::LevelCleared { level } => {
            draw_cleared(&mut Scene::new(buf, garden), level, card);
        }
        Overlay::Won { score } => draw_won(&mut Scene::new(buf, garden), score, card),
        Overlay::Lost { level, score } => {
            draw_lost(&mut Scene::new(buf, garden), level, score, card);
        }
    }
    vec![]
}

// a row of holes across an area, returning where they are, along with any saucepans above them
fn draw_moles(buf: &mut Buffer, area: Rect, moles: &[(f32, MoleLook)]) -> Vec<Rect> {
    let holes = (0..)
        .zip(moles)
        .map(|(i, &(mole_height, mole_look))| HoleSnapshot {
            pos_x: 2 * i,
            pos_y: 0,
            mole_height,
            mole_look,
            ..HoleSnapshot::default()
        })
        .collect();
    let snapshot = BoardSnapshot {
        holes,
        ..BoardSnapshot::default()
    };
    let mut layout = GameDisplay::new().draw(buf, area, &snapshot);
    for (hole, base) in layout.saucepans {
        layout.holes[hole] = layout.holes[hole].union(base);
    }
    layout.holes
}

// ---- The start screen ----

const TITLE_TEXT: &str = "WHACK-A-MOLE"; // where there's no room for the big letters
const TITLE_ROWS: u16 = 6; // the big letters, room for them to jump & the grass they stand on
const SMALL_TITLE_ROWS: u16 = 2;
const BIG_TITLE_HEIGHT: u16 = 20; // the least screen height that has room for it
const BELOW_MOLES: u16 = 5; // rows for the difficulties' signs & the description
const MIN_MOLES: (u16, u16) = (48, 11); // the smallest screen with room for moles
const MAX_WIDTH: u16 = 120; // any wider & the moles drift apart
const MAX_MOLES_HEIGHT: u16 = 16;
const PLANK_WIDTH: u16 = 19;

fn describe(difficulty: Difficulty) -> &'static str {
    match difficulty {
        Difficulty::Easy => "The moles are half asleep.",
        Difficulty::Medium => "The usual moles.",
        Difficulty::Hard => "They've found the saucepans.",
    }
}

// how a difficulty is written, always taking up the same space
fn label(number: usize, difficulty: Difficulty, is_selected: bool) -> String {
    let (before, after) = if is_selected {
        ('►', '◄')
    } else {
        (' ', ' ')
    };
    format!("{before} {number}  {} {after}", difficulty.name())
}

fn draw_start(scene: &mut Scene, selected: Difficulty, card: &CardSnapshot) -> Vec<Rect> {
    scene.clear_all(Color::Reset);
    let screen = scene.area;
    if screen.width < MIN_MOLES.0 || screen.height < MIN_MOLES.1 {
        return draw_start_list(scene, selected);
    }

    let width = screen.width.min(MAX_WIDTH);
    let has_big_title = width > title_width() + 2 && screen.height >= BIG_TITLE_HEIGHT;
    let title_rows = if has_big_title {
        TITLE_ROWS
    } else {
        SMALL_TITLE_ROWS
    };
    // an even height leaves the same room above the moles, for a saucepan, as below them
    let moles_height = (screen.height - title_rows - BELOW_MOLES).min(MAX_MOLES_HEIGHT) / 2 * 2;
    let spare = screen.height - title_rows - moles_height - BELOW_MOLES;
    let top = screen.y + spare / 2;
    if has_big_title {
        draw_title(scene, i32::from(top), card);
    } else {
        scene.centered_text(top.into(), TITLE_TEXT, Style::new().fg(GRASS).bold());
    }

    let area = Rect {
        x: screen.x + (screen.width - width) / 2,
        y: top + title_rows,
        width,
        height: moles_height,
    };
    draw_choices(scene, area, selected, card)
}

fn draw_choices(
    scene: &mut Scene,
    area: Rect,
    selected: Difficulty,
    card: &CardSnapshot,
) -> Vec<Rect> {
    let looks = Difficulty::ALL.map(|difficulty| match difficulty {
        Difficulty::Easy => MoleLook::Asleep {
            frame: card.idle_frame % 4,
        },
        Difficulty::Medium if card.idle_frame % 9 == 8 => MoleLook::Blinking,
        Difficulty::Medium => MoleLook::Unhurt,
        Difficulty::Hard => MoleLook::InSaucepan,
    });
    let mut moles: Vec<_> = card.mole_heights.into_iter().zip(looks).collect();
    let since_landing = card
        .whacked_for
        .and_then(|elapsed| elapsed.checked_sub(SWING_FALL));
    for (mole, difficulty) in moles.iter_mut().zip(Difficulty::ALL) {
        if let Some(elapsed) = since_landing
            && difficulty == selected
        {
            *mole = whacked_mole(elapsed, Duration::ZERO);
        }
    }
    let holes = draw_moles(scene.buf, area, &moles);

    let column = area.width / Difficulty::ALL.len() as u16;
    let mut choices = vec![];
    for (i, (difficulty, &hole)) in Difficulty::ALL.into_iter().zip(&holes).enumerate() {
        let is_selected = difficulty == selected;
        if is_selected {
            game_display::light_up(scene.buf, hole);
        }
        let plank_width = PLANK_WIDTH.min(column - 1);
        let center = hole.x + hole.width / 2;
        let plank = Rect::new(center - plank_width / 2, hole.bottom(), plank_width, 3);
        draw_choice_plank(
            scene,
            plank,
            &label(i + 1, difficulty, is_selected),
            is_selected,
        );
        choices.push(hole.union(plank).intersection(scene.area));
    }

    let hole = holes[0];
    let center = f32::from(area.x) + f32::from(area.width) * (2.0 * card.spade + 1.0) / 6.0;
    let middle = Position::new(center as u16, hole.y + hole.height / 2);
    let spade = if let Some(elapsed) = card.whacked_for {
        swing(middle, elapsed, Duration::ZERO)
    } else {
        // it hangs beside the mole's head, so as not to hide its face
        raised(Position::new(middle.x + hole.width / 5, middle.y))
    };
    whacker_display::draw(scene.buf, scene.area, &spade, hole.width * 5 / 8);
    let saucepan_frame = since_landing
        .map(|elapsed| frame_at(elapsed, SAUCEPAN_FRAME))
        .filter(|&frame| selected == Difficulty::Hard && frame < SAUCEPAN_FRAMES);
    if let (Some(frame), Some(&hole)) = (saucepan_frame, holes.last()) {
        game_display::draw_flying_saucepan(scene.buf, scene.area, hole, frame);
    }

    let description_row = i32::from(hole.bottom()) + 4;
    scene.centered_text(description_row, describe(selected), Style::new().fg(PAINT));
    choices
}

fn draw_choice_plank(scene: &mut Scene, plank: Rect, label: &str, is_selected: bool) {
    let (wood, style) = if is_selected {
        (Wood::NEW, Style::new().fg(WON_PAINT).bold())
    } else {
        let old = Wood {
            face: OLD_WOOD,
            top: OLD_WOOD_LIGHT,
            bottom: OLD_WOOD_DARK,
        };
        (old, Style::new().fg(OLD_PAINT))
    };
    let (left, top) = (i32::from(plank.x), i32::from(plank.y));
    let width = i32::from(plank.width);
    draw_plank(scene, left, top, width, plank.height, wood);
    let x = left + (width - label.chars().count() as i32) / 2;
    scene.text(x, top + 1, label, style);
}

// just the names, one above another, for a screen without room for the moles
fn draw_start_list(scene: &mut Scene, selected: Difficulty) -> Vec<Rect> {
    let screen = scene.area;
    let count = Difficulty::ALL.len() as u16;
    let title_rows = if screen.height >= count + SMALL_TITLE_ROWS {
        SMALL_TITLE_ROWS
    } else {
        0
    };
    let mut y = screen.y + screen.height.saturating_sub(title_rows + count) / 2;
    if title_rows > 0 {
        scene.centered_text(y.into(), TITLE_TEXT, Style::new().fg(GRASS).bold());
        y += title_rows;
    }

    let mut choices = vec![];
    for (i, difficulty) in Difficulty::ALL.into_iter().enumerate() {
        let is_selected = difficulty == selected;
        let label = label(i + 1, difficulty, is_selected);
        let color = if is_selected { WON_PAINT } else { OLD_PAINT };
        scene.centered_text(y.into(), &label, Style::new().fg(color));
        let width = label.chars().count() as u16;
        let area = Rect {
            x: screen.x + screen.width.saturating_sub(width) / 2,
            y,
            width,
            height: 1,
        };
        // the last two characters are only the marker
        let visible = area.intersection(screen);
        if visible.is_empty() || visible.width + 2 < width {
            break;
        }
        choices.push(visible);
        y += 1;
    }
    choices
}

fn title_width() -> u16 {
    TITLE
        .iter()
        .map(|letter| letter[0].len() as u16 + 1)
        .sum::<u16>()
        - 1
}

// letters cut from the lawn, coming up out of it one at a time like moles
fn draw_title(scene: &mut Scene, top: i32, card: &CardSnapshot) {
    let width = i32::from(title_width());
    let mut left = i32::from(scene.area.x) + (i32::from(scene.area.width) - width) / 2;
    let ground = top + i32::from(TITLE_ROWS) - 1;
    for (i, x) in (left - 2..left + width + 2).enumerate() {
        scene.put(x, ground, if i % 5 == 2 { 'v' } else { '_' }, GRASS);
    }

    for (i, letter) in TITLE.iter().enumerate() {
        let risen = progress(card.age, LETTER_GAP * i as u32, LETTER_RISE);
        let height = letter.len() as i32;
        let letter_width = letter[0].len() as i32;
        let letter_top = 2 * ground - (spring(risen) * height as f32).round() as i32;
        for (row, pixels) in letter.iter().enumerate() {
            let y = letter_top + row as i32;
            if y >= 2 * ground {
                break; // still underground
            }
            for (column, _) in pixels.match_indices('#') {
                // grass grows wherever it's open to the sky
                let is_covered = letter[..row].iter().any(|r| r[column..].starts_with('#'));
                let color = if is_covered { DIRT } else { GRASS };
                scene.pixel(left + column as i32, y, color);
            }
        }
        if risen > 0.0 && risen < 0.7 {
            for x in left..left + letter_width {
                scene.put(x, ground, '░', DUST);
            }
        }
        if i == TITLE_O && card.age == START_ARRIVAL {
            draw_lodger(scene, left + 2, ground - 3, card.idle_frame);
        }
        left += letter_width + 1;
    }
}

// the mole that lives in the title's O comes up for a look round every so often
fn draw_lodger(scene: &mut Scene, x: i32, y: i32, idle_frame: u32) {
    let step = idle_frame % 22;
    let eyes = if step == 9 { "-^-" } else { "o^o" };
    match step {
        3 | 14 => scene.text(x, y + 1, eyes, Style::new().fg(FACE)),
        4..=13 => {
            scene.text(x, y, eyes, Style::new().fg(FACE));
            scene.text(x, y + 1, "u u", Style::new().fg(FUR));
        }
        _ => {}
    }
}

// ---- The cards ----

// where everything on a card goes: its sign, with a strip of ground below for the moles
struct Plan {
    sign_top: i32,
    ground: Rect,
}

const GROUND_ROWS: u16 = 6; // enough for a mole
const MAX_GROUND_ROWS: u16 = 12; // any more & it dwarfs the sign
const MIN_GROUND_ROWS: u16 = 4;

impl Plan {
    // None if the sign doesn't fit
    fn new(area: Rect, sign: &Sign, max_ground_rows: u16) -> Option<Self> {
        if !sign.fits(area) {
            return None;
        }
        // a third of any extra room goes to the ground, and most of the rest above the sign
        let available = area.height - Sign::HEIGHT;
        let extra = available.saturating_sub(GROUND_ROWS);
        let ground_rows = available.min(GROUND_ROWS + extra / 3).min(max_ground_rows);
        let sign_top = area.y + (available - ground_rows) * 2 / 3;
        Some(Self {
            sign_top: sign_top.into(),
            ground: Rect {
                y: sign_top + Sign::HEIGHT,
                height: ground_rows,
                ..area
            },
        })
    }

    fn has_ground(&self) -> bool {
        self.ground.height >= MIN_GROUND_ROWS
    }
}

// a sign dropping in from above & landing with a thump
fn drop_sign(
    scene: &mut Scene,
    sign: &Sign,
    plan: &Plan,
    posts: &Posts,
    age: Duration,
    start: Duration,
) {
    if age < start {
        return;
    }
    let fallen = progress(age, start, SIGN_FALL).powi(2);
    let above = plan.sign_top + i32::from(Sign::HEIGHT + posts.length) - i32::from(scene.area.y);
    let top = plan.sign_top - ((1.0 - fallen) * above as f32).round() as i32;
    sign.draw(scene, top, posts);
    if fallen == 1.0 {
        let base = i32::from(plan.ground.y + posts.length) - 1;
        // it can round up to 1.0 a moment before landing
        posts.draw_dust(scene, base, age.saturating_sub(start + SIGN_FALL));
    }
}

// where a row of holes would be drawn
fn find_holes(scene: &Scene, area: Rect, count: usize) -> Vec<Rect> {
    let mut scratch = Buffer::empty(scene.buf.area);
    draw_moles(&mut scratch, area, &vec![(0.0, MoleLook::Unhurt); count])
}

// the middle of a hole's opening
fn opening(hole: Rect) -> Position {
    // all but the smallest holes have a rim in front
    let rows_below = if hole.height > 2 { 2 } else { 1 };
    Position::new(
        hole.x + hole.width / 2,
        hole.bottom().saturating_sub(rows_below),
    )
}

// the spade, raised over somewhere, without marking the spot
fn raised(target: Position) -> WhackerSnapshot {
    WhackerSnapshot {
        mouse: Position::MAX,
        target,
        lift: 1.0,
        falling: false,
        impact: None,
    }
}

// flowers lean in turn as a breeze goes by
fn is_bent(flower: usize, num_flowers: usize, idle_frame: u32) -> bool {
    idle_frame as usize % num_flowers.max(2) == flower
}

// ---- Level cleared ----

const SMALL_SPADE: u16 = 11; // the width of hole it's the right size for

fn draw_cleared(scene: &mut Scene, level: u32, card: &CardSnapshot) {
    let sign = Sign {
        heading: format!("LEVEL {level}"),
        heading_color: CLEARED_PAINT,
        lines: [
            "cleared".into(),
            String::new(),
            format!("Enter: on to level {}", level.saturating_add(1)),
        ],
    };
    let Some(plan) = Plan::new(scene.area, &sign, MAX_GROUND_ROWS) else {
        sign.draw_words(scene);
        return;
    };
    scene.clear_all(Color::Reset);
    if !plan.has_ground() {
        let posts = sign.posts(scene, iter::empty(), plan.ground.height);
        drop_sign(scene, &sign, &plan, &posts, card.age, CLEARED_SIGN);
        return;
    }

    // a hole for every level: this one's mole is about to get it, and the next one's is waiting
    let landing = LAST_SWING + SWING_FALL;
    let this_level = level.saturating_sub(1);
    let moles: Vec<_> = (0..NUM_LEVELS)
        .map(|i| {
            if i == this_level {
                whacked_mole(card.age, landing)
            } else if i == level {
                next_mole(card.idle_frame)
            } else {
                (0.0, MoleLook::Unhurt)
            }
        })
        .collect();
    let height = (plan.ground.height * 2 / 3).max(MIN_GROUND_ROWS);
    let area = Rect {
        y: plan.ground.bottom() - height,
        height,
        ..plan.ground
    };
    let holes = draw_moles(scene.buf, area, &moles);
    draw_soil(scene, holes[0].bottom()..scene.area.bottom());

    if let Some(&hole) = holes.get(this_level as usize) {
        let target = Position::new(opening(hole).x, opening(hole).y - 1);
        let spade = swing(target, card.age, LAST_SWING);
        whacker_display::draw(scene.buf, scene.area, &spade, hole.width.max(SMALL_SPADE));
    }

    // the posts go in between the holes
    let gaps = holes
        .windows(2)
        .map(|pair| (pair[0].right() + pair[1].x) / 2);
    let posts = sign.posts(scene, gaps, opening(holes[0]).y + 1 - plan.ground.y);
    drop_sign(scene, &sign, &plan, &posts, card.age, CLEARED_SIGN);

    let num_flowers = level.min(NUM_LEVELS) as usize;
    let stem = (holes[0].height * 3 / 4).max(2);
    for (i, &hole) in holes.iter().take(num_flowers).enumerate() {
        let growth = if i + 1 == num_flowers {
            settle(progress(card.age, CLEARED_FLOWER, FLOWER_GROWTH))
        } else {
            1.0
        };
        let bent = is_bent(i, num_flowers, card.idle_frame);
        let Position { x, y } = opening(hole);
        draw_flower(scene, (x.into(), y.into()), stem, growth, i, bent);
    }
}

// out in the open until the spade lands, then stunned, then gone
fn whacked_mole(age: Duration, landing: Duration) -> (f32, MoleLook) {
    if age < landing {
        return (1.0, MoleLook::Injured);
    }
    let frame = frame_at(age - landing, WHACKED_FRAME);
    if frame >= WHACKED_FRAMES {
        return (0.0, MoleLook::Unhurt);
    }
    let reaction = progress(age, landing, WHACKED_FRAME * WHACKED_FRAMES);
    let height = ((1.0 - reaction) / (1.0 - STUNNED_PART)).min(1.0);
    (height, MoleLook::Whacked { frame })
}

// comes up for a look at the sign every so often, and doesn't care for it
fn next_mole(idle_frame: u32) -> (f32, MoleLook) {
    match idle_frame % 14 {
        3 | 9 => (0.5, MoleLook::Unhurt),
        4 | 5 | 7 | 8 => (1.0, MoleLook::Unhurt),
        6 => (1.0, MoleLook::Blinking),
        _ => (0.0, MoleLook::Unhurt),
    }
}

// a swing with the same rhythm as the player's own
fn swing(target: Position, age: Duration, start: Duration) -> WhackerSnapshot {
    let landing = start + SWING_FALL;
    let fallen = progress(age, start, SWING_FALL);
    let lifted = progress(age, landing + SWING_REST, SWING_LIFT);
    let frame = frame_at(age.saturating_sub(landing), IMPACT_FRAME);
    WhackerSnapshot {
        lift: if lifted > 0.0 {
            spring(lifted)
        } else {
            1.0 - fallen.powi(2)
        },
        falling: fallen > 0.0 && fallen < 1.0,
        impact: (fallen == 1.0 && frame < IMPACT_FRAMES).then_some(Impact {
            position: target,
            hit: true,
            frame,
        }),
        ..raised(target)
    }
}

// ---- Won ----

const STRIPE_ROWS: u16 = 2;
const FLOWER_SPACING: u16 = 4;

fn draw_won(scene: &mut Scene, score: u32, card: &CardSnapshot) {
    // it takes up the same space all the time it's counting up
    let counted = (f64::from(score) * f64::from(progress(card.age, WON_SIGN, COUNT_UP))) as u32;
    let digits = score.to_string().len();
    let sign = Sign {
        heading: "YOU WIN".into(),
        heading_color: WON_PAINT,
        lines: [
            format!("Score {counted:>digits$}"),
            "The lawn is yours.".into(),
            "Enter: back to the start".into(),
        ],
    };
    let Some(plan) = Plan::new(scene.area, &sign, MAX_GROUND_ROWS) else {
        sign.draw_words(scene);
        return;
    };
    mow(scene, progress(card.age, Duration::ZERO, MOW));

    let ground = plan.ground;
    // Center the mole and its outstretched flag as a pair.
    // Limit the size of the mound on tall, narrow terminals too.
    let width = ground.width.saturating_sub(25).clamp(19, 37);
    let hole_area = Rect {
        x: ground.x + (ground.width - width) / 2 - 5,
        width,
        ..ground
    };
    // hang the sign higher if there's room, so that the flag can be waved over the mole's head
    let mut ceiling = ground.y;
    let mut flag = None;
    if plan.has_ground() {
        let hole = find_holes(scene, hole_area, 1)[0];
        let paw = opening(hole).y;
        let wanted = WhiteFlag::new(2 * (paw - hole.y));
        let highest = scene.area.y + Sign::HEIGHT;
        ceiling = paw.saturating_sub(wanted.rows()).clamp(highest, ground.y);
        flag = Some(wanted.fitted(paw - ceiling));
    }
    let sign_top = i32::from(ceiling - Sign::HEIGHT);

    if card.age >= WON_SIGN {
        let fallen = progress(card.age, WON_SIGN, SIGN_FALL).powi(2);
        let travel = ceiling - scene.area.y;
        let top = sign_top - ((1.0 - fallen) * f32::from(travel)).round() as i32;
        let left = scene.area.x + (scene.area.width - sign.width()) / 2;
        for x in [left + 1, left + sign.width() - 2] {
            for y in 2 * i32::from(scene.area.y)..=2 * top {
                scene.pixel(x.into(), y, SHAFT);
            }
        }
        sign.draw(scene, top, &sign.posts(scene, iter::empty(), 0));
    }
    let Some(flag) = flag.filter(|_| card.age >= MOW) else {
        return;
    };

    let risen = settle(progress(card.age, SURRENDER, SURRENDER_RISE));
    let hole = draw_moles(scene.buf, hole_area, &[(risen, MoleLook::Injured)])[0];
    let spade_scale = (f32::from(ground.height) / 7.5).min(f32::from(ground.width) / 36.0);
    let spade_x = f32::from(ground.right()) - 2.0 * spade_scale - 1.9;
    let limit = (spade_x - 2.0 * spade_scale) as u16 - 1;

    let left = ground.x + 2..hole.x.saturating_sub(2);
    let right = hole.right() + 15..limit.saturating_sub(2);
    let spots: Vec<u16> = left
        .step_by(FLOWER_SPACING.into())
        .chain(right.step_by(FLOWER_SPACING.into()))
        .collect();
    let last_to_grow = WON_ARRIVAL.saturating_sub(WON_FLOWERS + FLOWER_GROWTH);
    let breeze = frame_at(WAVE_FRAME * card.idle_frame, IDLE_FRAME);
    for (i, &x) in spots.iter().enumerate() {
        let start = WON_FLOWERS + last_to_grow * i as u32 / spots.len() as u32;
        let growth = settle(progress(card.age, start, FLOWER_GROWTH));
        let y = ground.bottom() - 1 - i as u16 % 2;
        let stem = ground.height / 3;
        let bent = is_bent(i, spots.len(), breeze);
        draw_flower(scene, (x.into(), y.into()), stem, growth, i, bent);
    }

    let lift = settle(progress(card.age, SURRENDER + SURRENDER_RISE, FLAG_LIFT));
    if lift > 0.0 {
        if card.idle_frame % SURRENDER_BLINK >= SURRENDER_BLINK - BLINK_FRAMES
            && let Some(eye) = hole.positions().find(|p| scene.buf[*p].symbol() == "o")
        {
            scene.buf[eye].set_char('-');
        }
        let space = Rect::new(
            ground.x,
            ceiling,
            limit - ground.x,
            ground.bottom() - ceiling,
        );
        let face = find_face(scene, hole);
        flag.draw(
            &mut Scene::new(scene.buf, space),
            opening(hole),
            face,
            lift,
            WAVE_FRAME * card.idle_frame,
        );
    }
    plant_spade(
        &mut Scene::new(scene.buf, ground),
        ground,
        spade_x,
        spade_scale,
        card.age,
    );
}

// from one eye to the other & down to the mouth of an injured mole, once it's all the way up
fn find_face(scene: &Scene, hole: Rect) -> Rect {
    let black_eye = hole.positions().find(|p| scene.buf[*p].symbol() == "~");
    black_eye.map_or(Rect::ZERO, |eye| {
        let Position { x, y } = opening(hole);
        let half = eye.x - x;
        Rect::new(x - half, eye.y, 2 * half + 1, y - eye.y)
    })
}

// stripes, mown one way then the other, over whatever was there
fn mow(scene: &mut Scene, mown: f32) {
    let area = scene.area;
    let width = i32::from(area.width);
    let num_stripes = area.height.div_ceil(STRIPE_ROWS);
    for stripe in 0..num_stripes {
        let part = (mown * f32::from(num_stripes) - f32::from(stripe)).clamp(0.0, 1.0);
        let length = (part * width as f32).round() as i32;
        let goes_right = stripe % 2 == 0;
        let column = |i: i32| {
            let i = if goes_right { i } else { width - 1 - i };
            i32::from(area.x) + i
        };
        let top = i32::from(area.y + stripe * STRIPE_ROWS);
        for i in 0..length {
            for y in top..top + i32::from(STRIPE_ROWS) {
                scene.clear(column(i), y, STRIPES[usize::from(goes_right)]);
            }
        }
        if part > 0.0 && part < 1.0 {
            for i in length..length + 5 {
                for y in 2 * top..2 * top + 3 {
                    scene.pixel(column(i), y, GRIP);
                }
            }
            for i in [length, length + 4] {
                scene.pixel(column(i), 2 * top + 3, BLADE_EDGE);
            }
        }
    }
}

// Bob's finished with it: it drops blade first into the lawn & stays there
fn plant_spade(scene: &mut Scene, ground: Rect, x: f32, scale: f32, age: Duration) {
    if age < WON_FLOWERS {
        return;
    }
    let fallen = progress(age, WON_FLOWERS, SIGN_FALL).powi(2);
    let surface = 2.0 * f32::from(ground.bottom() - 1);
    let hand = (
        x,
        surface - 8.4 * scale - (1.0 - fallen) * 2.0 * f32::from(ground.height),
    );
    // what's in the ground is out of sight
    let above_ground = Rect {
        height: ground.bottom() - 1 - scene.area.y,
        ..scene.area
    };
    whacker_display::draw_posed(scene.buf, above_ground, hand, scale, -90.0);
    let reach = (2.0 * scale).ceil() as i32;
    for i in -reach..=reach {
        let blade = if i % 2 == 0 { 'v' } else { '_' };
        scene.put(x as i32 + i, i32::from(ground.bottom()) - 1, blade, GRASS);
    }
}

// ---- Lost ----

// where eyes open in the dark, as parts of the way across & down
const EYES_AT: [(f32, f32); 12] = [
    (0.45, 0.30),
    (0.02, 0.45),
    (0.75, 0.55),
    (0.20, 0.20),
    (0.98, 0.35),
    (0.60, 0.10),
    (0.02, 0.10),
    (0.35, 0.60),
    (0.98, 0.55),
    (0.15, 0.50),
    (0.80, 0.25),
    (0.02, 0.28),
];
const CRESCENT: [&str; 6] = [".##.", "##..", "##..", "##..", "###.", ".###"];

fn draw_lost(scene: &mut Scene, level: u32, score: u32, card: &CardSnapshot) {
    let sign = Sign {
        heading: "YOU LOSE".into(),
        heading_color: LOST_PAINT,
        lines: [
            "Under new management.".into(),
            format!("Level {level} of {NUM_LEVELS}. Score {score}."),
            "Enter: back to the start".into(),
        ],
    };
    let Some(plan) = Plan::new(scene.area, &sign, GROUND_ROWS) else {
        sign.draw_words(scene);
        return;
    };
    draw_night(scene, card);
    if card.age < LOST_SIGN {
        return;
    }

    // unlike the others, this one is pushed up from below: by the moles, if there's room for them
    let width = (sign.width() * 4 / 3).min(plan.ground.width);
    let hole_area = Rect {
        x: plan.ground.x + (plan.ground.width - width) / 2,
        width,
        ..plan.ground
    };
    let holes = find_holes(scene, hole_area, 3);
    let has_moles = plan.has_ground();
    let (post_length, horizon) = if has_moles {
        (holes[0].y - plan.ground.y, holes[0].y + 1)
    } else {
        (plan.ground.height, scene.area.bottom())
    };
    let heads = holes.iter().map(|&hole| opening(hole).x);
    let posts = sign.posts(scene, heads, post_length);

    let pushed = settle(progress(card.age, LOST_SIGN, SIGN_PUSH));
    let below = i32::from(horizon) - plan.sign_top;
    let top = plan.sign_top + ((1.0 - pushed) * below as f32).round() as i32;
    // it comes up from behind the holes
    let above_ground = Rect {
        height: horizon - scene.area.y,
        ..scene.area
    };
    sign.draw(&mut Scene::new(scene.buf, above_ground), top, &posts);
    if has_moles {
        draw_gloating_moles(scene, hole_area, pushed, card.idle_frame);
    }
}

fn draw_night(scene: &mut Scene, card: &CardSnapshot) {
    let area = scene.area;
    let fallen = progress(card.age, Duration::ZERO, NIGHTFALL);
    let dark_rows = (fallen * f32::from(area.height)).round() as u16;
    for position in area.positions().filter(|p| p.y < area.y + dark_rows) {
        scene.clear(position.x.into(), position.y.into(), NIGHT);
    }
    if fallen < 1.0 {
        return;
    }
    let (left, top) = (i32::from(area.x), i32::from(area.y));
    let moon_x = i32::from(area.right()) - 4;
    scene.picture(moon_x, 2 * top + 1, &CRESCENT, MOON);

    for (i, (across, down)) in (0..).zip(EYES_AT) {
        if card.age < FIRST_EYES + EYES_GAP * i {
            break;
        }
        let x = left + (across * (f32::from(area.width) - 3.0)).round() as i32;
        let y = top + (down * f32::from(area.height)).round() as i32;
        let is_blinking = (card.idle_frame + 3 * i) % 8 == 7;
        let eyes = if is_blinking { "- -" } else { "o o" };
        scene.text(x, y, eyes, Style::new().fg(EYES));
    }
}

// two to hold up the sign, and one between them jumping about with Bob's spade
fn draw_gloating_moles(scene: &mut Scene, area: Rect, risen: f32, idle_frame: u32) {
    let is_ducking = risen == 1.0 && !idle_frame.is_multiple_of(2);
    let holding = (risen, MoleLook::Smug);
    let jumping = (if is_ducking { 0.67 } else { risen }, MoleLook::Smug);
    let holes = draw_moles(scene.buf, area, &[holding, jumping, holding]);
    draw_soil(scene, holes[0].bottom()..scene.area.bottom());

    let middle = holes[1];
    let scale = f32::from(middle.height) / 5.0;
    let jump = if is_ducking { 0.0 } else { 2.0 };
    let underground = (1.0 - risen) * 2.0 * f32::from(middle.height);
    let hand = (
        f32::from(middle.right()) + 0.5,
        2.0 * f32::from(middle.bottom() - 1) - jump + underground,
    );
    let above_ground = Rect {
        height: middle.bottom() - scene.area.y,
        ..scene.area
    };
    let angle = SPADE_WAVE[idle_frame as usize % SPADE_WAVE.len()];
    whacker_display::draw_posed(scene.buf, above_ground, hand, scale, angle);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::{
        AIM, BREATHER, CLEARED_ARRIVAL, FLAG, FLAG_FOLD, FLAG_KNOB, FLAG_POLE, FLAG_SHADE,
        LOST_ARRIVAL, PEEK, POLLEN, SPADE_ENTRY, WAVE, WAVES, WOOD, WOOD_DARK,
    };

    // the whole of an 80x24 terminal above the controls, and the garden inside its border
    const SCREEN: Rect = Rect::new(0, 0, 80, 23);
    const GARDEN: Rect = Rect::new(1, 1, 46, 14);

    const CLEARED: Overlay = Overlay::LevelCleared { level: 2 };
    const WON: Overlay = Overlay::Won { score: 12300 };
    const LOST: Overlay = Overlay::Lost {
        level: 3,
        score: 1200,
    };

    fn start(selected: Difficulty) -> Overlay {
        Overlay::Start { selected }
    }

    // a card some time after it was shown
    fn at(overlay: &Overlay, age: Duration, idle_frame: u32) -> CardSnapshot {
        let mut card = CardSnapshot {
            age,
            idle_frame,
            ..CardSnapshot::default()
        };
        if let Overlay::Start { selected } = overlay
            && age == START_ARRIVAL
        {
            let index = Difficulty::ALL.iter().position(|d| d == selected).unwrap();
            card.spade = index as f32;
            card.mole_heights = [PEEK; 3];
            card.mole_heights[index] = 1.0;
        }
        card
    }

    fn arrival(overlay: &Overlay) -> Duration {
        match overlay {
            Overlay::Start { .. } => START_ARRIVAL,
            Overlay::LevelCleared { .. } => CLEARED_ARRIVAL,
            Overlay::Won { .. } => WON_ARRIVAL,
            Overlay::Lost { .. } => LOST_ARRIVAL,
        }
    }

    fn arrived(overlay: &Overlay, idle_frame: u32) -> CardSnapshot {
        at(overlay, arrival(overlay), idle_frame)
    }

    fn drawn(overlay: &Overlay, card: &CardSnapshot) -> Buffer {
        let mut buf = Buffer::empty(SCREEN);
        draw(&mut buf, SCREEN, GARDEN, overlay, card);
        buf
    }

    fn text_in(buf: &Buffer, area: Rect) -> String {
        area.rows()
            .map(|row| row.positions().map(|p| buf[p].symbol()).collect::<String>() + "\n")
            .collect()
    }

    fn text(buf: &Buffer) -> String {
        text_in(buf, buf.area)
    }

    #[test]
    fn the_selected_difficulty_is_marked_and_described() {
        let mut descriptions = vec![];
        for selected in Difficulty::ALL {
            let overlay = start(selected);
            let text = text(&drawn(&overlay, &arrived(&overlay, 0)));

            for (number, difficulty) in (1..).zip(Difficulty::ALL) {
                let name = difficulty.name();
                assert!(text.contains(&format!("{number}  {name}")), "{text}");
                let marked = text.contains(&format!("► {number}  {name} ◄"));
                assert_eq!(marked, difficulty == selected, "{text}");
            }
            assert!(text.contains(describe(selected)), "{text}");
            descriptions.push(describe(selected));
        }
        descriptions.dedup();
        assert_eq!(descriptions.len(), 3);
    }

    #[test]
    fn the_mouse_is_marked_anywhere_on_the_start_screen_and_nowhere_on_the_cards() {
        for screen in [SCREEN, Rect::new(0, 0, 30, 8)] {
            for mouse in screen.positions() {
                let overlay = start(Difficulty::Medium);
                let mut card = arrived(&overlay, 0);
                card.mouse = Some(mouse);
                let mut buf = Buffer::empty(screen);

                draw(&mut buf, screen, screen, &overlay, &card);

                let marked: Vec<_> = screen.positions().filter(|p| buf[*p].bg == AIM).collect();
                assert_eq!(marked, [mouse]);
            }
        }
        for overlay in [CLEARED, WON, LOST] {
            let mut card = arrived(&overlay, 0);
            card.mouse = Some((20, 8).into());
            let buf = drawn(&overlay, &card);
            assert!(SCREEN.positions().all(|p| buf[p].bg != AIM));
        }
    }

    #[test]
    fn a_whacked_difficulty_is_stunned_while_the_other_moles_look_on() {
        for (index, selected) in Difficulty::ALL.into_iter().enumerate() {
            let overlay = start(selected);
            let mut card = arrived(&overlay, 0);
            // the spade is off the mole's face again by now
            card.whacked_for = Some(SWING_FALL + SWING_REST + SWING_LIFT);
            let mut buf = Buffer::empty(SCREEN);

            let choices = draw(&mut buf, SCREEN, GARDEN, &overlay, &card);

            for (i, &area) in choices.iter().enumerate() {
                let is_stunned = text_in(&buf, area).contains('x');
                assert_eq!(is_stunned, i == index, "{}", text(&buf));
            }
        }
    }

    #[test]
    fn the_swing_that_starts_a_game_can_be_seen_coming_down_and_lifting() {
        let overlay = start(Difficulty::Medium);
        let at = |since| {
            let mut card = arrived(&overlay, 0);
            card.whacked_for = since;
            drawn(&overlay, &card)
        };
        let moments = [
            None,
            Some(SWING_FALL / 2),
            Some(SWING_FALL),
            Some(SWING_FALL + SWING_REST + SWING_LIFT / 4),
        ]
        .map(at);
        for (i, moment) in moments.iter().enumerate() {
            assert!(!moments[..i].contains(moment), "moment {i}");
        }
    }

    #[test]
    fn a_sign_a_moment_from_landing_does_not_crash() {
        for (overlay, sign) in [(CLEARED, CLEARED_SIGN), (WON, WON_SIGN)] {
            // so close that the part of the fall that's done rounds up to all of it
            let age = sign + SIGN_FALL - Duration::from_nanos(1);
            assert_eq!(progress(age, sign, SIGN_FALL), 1.0);

            drawn(&overlay, &at(&overlay, age, 0));
        }
    }

    #[test]
    fn a_difficulty_can_be_chosen_as_soon_as_the_start_screen_appears() {
        let overlay = start(Difficulty::Medium);
        let mut buf = Buffer::empty(SCREEN);

        let choices = draw(&mut buf, SCREEN, GARDEN, &overlay, &CardSnapshot::default());

        assert_eq!(choices.len(), 3);
    }

    #[test]
    fn every_reported_choice_is_on_screen_with_its_name_in_it_at_any_size() {
        for (width, height) in (1..100)
            .step_by(3)
            .flat_map(|w| (1..32).map(move |h| (w, h)))
        {
            let screen = Rect::new(0, 0, width, height);
            for selected in Difficulty::ALL {
                let overlay = start(selected);
                let mut buf = Buffer::empty(screen);

                let choices = draw(&mut buf, screen, screen, &overlay, &arrived(&overlay, 1));

                assert!(width < 12 || height < 3 || choices.len() == 3);
                for (area, difficulty) in choices.iter().zip(Difficulty::ALL) {
                    assert_eq!(area.intersection(screen), *area);
                    let text = text_in(&buf, *area);
                    assert!(text.contains(difficulty.name()), "{width}x{height}: {text}");
                }
                for (i, area) in choices.iter().enumerate() {
                    assert!(choices[..i].iter().all(|other| !other.intersects(*area)));
                }
            }
        }
    }

    #[test]
    fn cards_say_what_happened_and_what_enter_does_the_whole_time_they_wait() {
        for frame in 0..40 {
            for (overlay, expected) in [
                (CLEARED, vec!["cleared", "Enter: on to level 3"]),
                (WON, vec!["Score 12300", "Enter: back to the start"]),
                (
                    LOST,
                    vec!["Level 3 of 5", "Score 1200", "Enter: back to the start"],
                ),
            ] {
                let text = text(&drawn(&overlay, &arrived(&overlay, frame)));
                for words in expected {
                    assert!(text.contains(words), "{words} at {frame}:\n{text}");
                }
            }
        }
    }

    #[test]
    fn cards_have_no_choices_and_stay_inside_the_garden_at_any_size() {
        let garden_sizes = (0..60)
            .step_by(3)
            .flat_map(|w| (0..24).map(move |h| (w, h)));
        for (width, height) in garden_sizes {
            let garden = Rect::new(3, 2, width, height);
            for overlay in [CLEARED, WON, LOST] {
                for step in 0..=4 {
                    let screen = Rect::new(0, 0, 70, 30);
                    let mut buf = Buffer::empty(screen);
                    let card = at(&overlay, arrival(&overlay) * step / 4, step);

                    let choices = draw(&mut buf, screen, garden, &overlay, &card);

                    assert!(choices.is_empty());
                    let blank = Buffer::empty(buf.area);
                    for position in buf.area.positions().filter(|p| !garden.contains(*p)) {
                        assert_eq!(buf[position], blank[position], "{overlay:?} {position}");
                    }
                }
            }
        }
    }

    #[test]
    fn nothing_crashes_part_way_through_arriving_on_a_tiny_or_large_screen() {
        let sizes = [
            (0, 0),
            (1, 1),
            (5, 40),
            (40, 2),
            (30, 9),
            (80, 23),
            (200, 60),
        ];
        for (width, height) in sizes {
            let screen = Rect::new(0, 0, width, height);
            for overlay in [start(Difficulty::Hard), CLEARED, WON, LOST] {
                for step in 0..=20 {
                    let mut card = at(&overlay, arrival(&overlay) * step / 20, 0);
                    card.spade = SPADE_ENTRY * step as f32 / 20.0;
                    draw(&mut Buffer::empty(screen), screen, screen, &overlay, &card);
                }
            }
        }
    }

    #[test]
    fn something_changes_with_every_idle_frame() {
        for overlay in [
            start(Difficulty::Easy),
            start(Difficulty::Medium),
            start(Difficulty::Hard),
            Overlay::LevelCleared { level: 1 },
            CLEARED,
            Overlay::LevelCleared { level: NUM_LEVELS },
            WON,
            LOST,
        ] {
            for frame in 0..60 {
                let before = drawn(&overlay, &arrived(&overlay, frame));
                let after = drawn(&overlay, &arrived(&overlay, frame + 1));
                assert!(before != after, "{overlay:?} is still at {frame}");
            }
        }
    }

    #[test]
    fn the_score_counts_up_without_moving_the_words_around_it() {
        let mut scores = vec![];
        for step in 0..=40 {
            let text = text(&drawn(&WON, &at(&WON, WON_ARRIVAL * step / 40, 0)));
            let line = text.lines().find(|line| line.contains("Score"));
            if let Some((before, after)) = line.and_then(|line| line.split_once("Score")) {
                let score: u32 = after
                    .split_whitespace()
                    .find_map(|word| word.parse().ok())
                    .unwrap();
                scores.push((before.chars().count(), score));
            }
        }

        assert!(scores.is_sorted_by_key(|(_, score)| *score), "{scores:?}");
        assert!(scores[0].1 < 12300);
        assert_eq!(scores.last().unwrap().1, 12300);
        assert!(scores.iter().all(|(x, _)| *x == scores[0].0), "{scores:?}");
    }

    #[test]
    fn each_cleared_level_is_a_flower_and_the_last_one_grows_last() {
        let flowers = |overlay: &Overlay, age| {
            let buf = drawn(overlay, &at(overlay, age, 0));
            text(&buf).matches("\\│/").count() as u32
        };
        for level in 1..NUM_LEVELS {
            let overlay = Overlay::LevelCleared { level };
            assert_eq!(flowers(&overlay, Duration::ZERO), level - 1);
            assert_eq!(flowers(&overlay, CLEARED_ARRIVAL), level);
        }
    }

    #[test]
    fn winning_leaves_a_mown_lawn_and_losing_leaves_it_dark() {
        let backgrounds = |overlay: &Overlay| {
            let buf = drawn(overlay, &arrived(overlay, 0));
            let count = |color| GARDEN.positions().filter(|p| buf[*p].bg == color).count();
            (count(STRIPES[0]) + count(STRIPES[1]), count(NIGHT))
        };

        let (mown, dark) = backgrounds(&WON);
        assert!(mown > 150 && dark == 0, "{mown} {dark}");
        let (mown, dark) = backgrounds(&LOST);
        assert!(mown == 0 && dark > 150, "{mown} {dark}");
    }

    #[test]
    fn nothing_gets_in_the_way_of_the_moles_faces_on_common_terminals() {
        // the garden on 80x24, 100x30, 120x40, 160x50 & 200x60 terminals
        for (width, height) in [(46, 14), (58, 18), (70, 25), (94, 32), (118, 39)] {
            let garden = Rect::new(0, 0, width, height);
            for frame in 0..6 {
                for (overlay, eye, expected) in [(LOST, "¬", 6), (WON, "~", 1)] {
                    let mut buf = Buffer::empty(garden);
                    draw(
                        &mut buf,
                        garden,
                        garden,
                        &overlay,
                        &arrived(&overlay, frame),
                    );
                    let text = text(&buf);
                    assert_eq!(text.matches(eye).count(), expected, "{text}");
                    // the moles that won are carrying their sign, so it's never in front of them
                    let is_wood = |p: Position| [WOOD_DARK, WOOD].contains(&buf[p].bg);
                    for row in garden.rows().filter(|_| overlay == LOST) {
                        if text_in(&buf, row).contains(eye) {
                            assert!(!row.positions().any(is_wood), "{text}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_hanging_sign_lands_without_kicking_dirt_onto_its_bottom_edge() {
        let landing = drawn(&WON, &at(&WON, WON_SIGN + SIGN_FALL, 0));
        let final_frame = drawn(&WON, &arrived(&WON, 0));
        for x in GARDEN.x..GARDEN.right() {
            let p = (x, GARDEN.y + Sign::HEIGHT - 1);
            assert_eq!(landing[p], final_frame[p]);
        }
    }

    // the garden on 80x24, 100x30, 120x40, 160x50 & 200x60 terminals
    const COMMON_GARDENS: [(u16, u16); 5] = [(46, 14), (58, 18), (70, 25), (94, 32), (118, 39)];

    fn won_in(garden: Rect, card: &CardSnapshot) -> Buffer {
        let mut buf = Buffer::empty(garden);
        draw(&mut buf, garden, garden, &WON, card);
        buf
    }

    // where the flag's cloth is, leaving out the flowers' white petals & the steel of Bob's spade
    fn find_cloth(buf: &Buffer) -> Vec<(i32, i32)> {
        let spade = find(buf, &[GRIP]).iter().map(|(x, _)| x - 4).min();
        let flowers = find(buf, &[POLLEN]);
        let is_petal = |(x, y): (i32, i32)| {
            let is_near = |flower: &(i32, i32)| (x - flower.0).abs() + (y - flower.1).abs() <= 2;
            flowers.iter().any(is_near)
        };
        let mut cloth = find(buf, &[FLAG, FLAG_FOLD, FLAG_SHADE]);
        cloth.retain(|p| !is_petal(*p) && Some(p.0) < spade);
        cloth
    }

    // where any of some colors are, in pixels
    fn find(buf: &Buffer, colors: &[Color]) -> Vec<(i32, i32)> {
        let found = |p: Position| {
            let cell = &buf[p];
            let halves = match cell.symbol() {
                "▀" => [cell.fg, cell.bg],
                "▄" => [cell.bg, cell.fg],
                _ => [cell.bg; 2],
            };
            (0..)
                .zip(halves)
                .filter(|(_, color)| colors.contains(color))
                .map(move |(half, _)| (p.x.into(), 2 * i32::from(p.y) + half))
        };
        buf.area.positions().flat_map(found).collect()
    }

    fn paw(buf: &Buffer) -> i32 {
        let grip = buf.area.positions().find(|p| buf[*p].symbol() == "≡");
        grip.expect("claws around the pole").x.into()
    }

    // waving & having a breather
    fn all_waves() -> impl Iterator<Item = u32> {
        0..(WAVE * WAVES + BREATHER).div_duration_f32(WAVE_FRAME) as u32
    }

    #[test]
    fn surrender_keeps_the_whole_sign_clear() {
        for width in [30, 40, 45, 46, 58, 70, 95, 180] {
            for height in [12, 13, 14, 15, 17, 20, 25, 29, 33, 60] {
                let garden = Rect::new(0, 0, width, height);
                // the sign has landed & the mole hasn't come up yet
                let before = won_in(garden, &at(&WON, SURRENDER, 0));
                let sign: Vec<_> = garden
                    .positions()
                    .filter(|p| [WOOD, WOOD_DARK].contains(&before[*p].bg))
                    .collect();
                assert!(!sign.is_empty());
                for frame in all_waves().step_by(5) {
                    let after = won_in(garden, &arrived(&WON, frame));
                    for &p in &sign {
                        assert_eq!(after[p], before[p], "{garden:?} {p:?} frame {frame}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_wave_takes_the_flag_to_both_sides_with_the_cloth_trailing_behind() {
        for (width, height) in COMMON_GARDENS {
            let garden = Rect::new(0, 0, width, height);
            let moments: Vec<_> = all_waves()
                .map(|frame| {
                    let buf = won_in(garden, &arrived(&WON, frame));
                    let tip = find(&buf, &[FLAG_KNOB])[0].0;
                    let cloth = find_cloth(&buf);
                    let left = cloth.iter().map(|(x, _)| tip - x).max().unwrap();
                    let right = cloth.iter().map(|(x, _)| x - tip).max().unwrap();
                    (tip - paw(&buf), left, right)
                })
                .collect();

            let place = format!("{width}x{height}: {moments:?}");
            assert!(moments.iter().any(|(tip, ..)| *tip <= -3), "{place}");
            assert!(moments.iter().any(|(tip, ..)| *tip >= 1), "{place}");
            // all on one side of the pole, then all on the other
            let is_left = |(_, left, right): &(i32, i32, i32)| *left >= 4 && *right <= 0;
            let is_right = |(_, left, right): &(i32, i32, i32)| *left <= 0 && *right >= 4;
            assert!(moments.iter().any(is_left), "{place}");
            assert!(moments.iter().any(is_right), "{place}");
            // it only streams to the left while the pole goes right, or just after
            for pair in moments.windows(8).filter(|pair| is_left(&pair[7])) {
                assert!(pair[7].0 >= pair[0].0, "{pair:?} in {place}");
            }
        }
    }

    #[test]
    fn the_flag_stays_smaller_than_the_mole_and_never_hides_its_face() {
        // how much cloth there is in each garden, in pixels
        for ((width, height), size) in COMMON_GARDENS.into_iter().zip([28, 28, 54, 130, 130]) {
            for frame in all_waves() {
                let garden = Rect::new(0, 0, width, height);
                let buf = won_in(garden, &arrived(&WON, frame));
                let text = text(&buf);
                let cloth = find_cloth(&buf).len();
                assert!(cloth <= size * 5 / 4, "{cloth} at {frame}:\n{text}");
                // it's bunched up & partly behind the head for a moment as it turns
                assert!(cloth >= size / 8, "{cloth} at {frame}:\n{text}");
                let face = ["~", "^", "ω"].map(|part| text.matches(part).count());
                assert_eq!(face, [1; 3], "{width}x{height} at {frame}:\n{text}");
                let eyes = text.lines().find(|line| line.contains('~')).unwrap();
                assert!(eyes.contains(['o', '-']), "{width}x{height} at {frame}");
            }
        }
    }

    #[test]
    fn the_flag_has_air_above_it_and_the_mole_has_only_one_resting_paw() {
        for (w, h) in [(46, 14), (70, 25), (118, 39)] {
            let area = Rect::new(0, 0, w, h);
            let mut buf = Buffer::empty(area);
            draw(&mut buf, area, area, &WON, &arrived(&WON, 0));
            assert_eq!(text(&buf).matches('(').count(), 4);
            let first = area
                .positions()
                .find(|p| [buf[*p].fg, buf[*p].bg].contains(&FLAG_KNOB))
                .unwrap();
            assert!(STRIPES.contains(&buf[first].fg));
        }
    }

    #[test]
    fn surrender_keeps_moving_for_a_minute_and_blinks_the_good_eye() {
        let mut last = drawn(&WON, &arrived(&WON, 0));
        let mut still_for = 0;
        let mut blinks = 0;
        for frame in 1..=1200 {
            let buf = drawn(&WON, &arrived(&WON, frame));
            still_for = if buf == last { still_for + 1 } else { 0 };
            assert!(still_for < 6, "still at {frame}");
            if text(&buf).contains("- ^ ~") {
                blinks += 1;
            }
            last = buf;
        }
        assert!((10..40).contains(&blinks), "{blinks}");
    }

    #[test]
    fn the_cloth_has_no_holes() {
        for (width, height) in COMMON_GARDENS {
            for frame in all_waves() {
                let garden = Rect::new(0, 0, width, height);
                let buf = won_in(garden, &arrived(&WON, frame));
                let cloth = find_cloth(&buf);
                // the pole goes in front of it
                let filled = [&cloth[..], &find(&buf, &[FLAG_POLE, FLAG_KNOB])].concat();
                for (x, y) in cloth.iter().map(|(x, y)| (x + 1, *y)) {
                    let around = [(x + 1, y), (x, y - 1), (x, y + 1)];
                    assert!(
                        filled.contains(&(x, y)) || !around.iter().all(|p| cloth.contains(p)),
                        "{width}x{height}: hole at {x},{y}, frame {frame}\n{}",
                        text(&buf)
                    );
                }
            }
        }
    }

    #[test]
    fn the_paw_swings_with_the_flag() {
        let (paws, tips): (Vec<_>, Vec<_>) = all_waves()
            .map(|frame| {
                let buf = drawn(&WON, &arrived(&WON, frame));
                (paw(&buf), find(&buf, &[FLAG_KNOB])[0].0)
            })
            .unzip();
        let reach = |places: &[i32]| places.iter().max().unwrap() - places.iter().min().unwrap();
        assert_eq!(reach(&paws), 2);
        assert!(reach(&tips) > reach(&paws) + 2);
    }

    #[test]
    fn only_the_moles_put_their_sign_up_from_below() {
        // where the sign's heading first shows up
        let first_row = |overlay: &Overlay| {
            (0..=100).find_map(|step| {
                let buf = drawn(overlay, &at(overlay, arrival(overlay) * step / 100, 0));
                let is_sign = |p: &ratatui::layout::Position| buf[*p].bg == crate::animation::WOOD;
                GARDEN.positions().find(is_sign).map(|p| p.y)
            })
        };

        assert!(first_row(&CLEARED) < Some(GARDEN.y + 3));
        assert!(first_row(&WON) < Some(GARDEN.y + 3));
        assert!(first_row(&LOST) > Some(GARDEN.y + 8));
    }
}
