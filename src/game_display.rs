// GameDisplay - Owned by Renderer; takes a BoardSnapshot and draws it as text art

use crate::animation::{
    AIMED_DIRT, AIMED_GRASS, BLACK_EYE, BLADE, BLADE_EDGE, BLADE_SHINE, CLANG, CLANG_COLOR,
    FIRST_STAR_FRAME, INJURED_FUR, LEAVING_EYES, NUM_STARS, POINTS, SAUCEPAN_DISTANCE,
    SAUCEPAN_FRAMES, SAUCEPAN_TURNS, SHAFT, SNORE, STAR_TURN, STARS, SUITCASE, SUITCASE_HANDLE,
    SUITCASE_STRAP, WHACKED_FACE, WHACKED_FUR, WINCING_FACE, WINCING_FUR,
};
use crate::message_format::{BoardLayout, BoardSnapshot, MoleLook};
use crate::whacker_display;
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Position, Rect},
    style::{Color, Style},
};

use std::f32::consts::TAU;

pub const GRASS: Color = Color::Indexed(82);
pub const DIRT: Color = Color::Indexed(173);
pub const FUR: Color = Color::Indexed(221);
pub const FACE: Color = Color::Indexed(213);

// Largest first. Rows are centered, one cell per character.
// The last mound row is the opening (the widest row). The full mole
// sets the height above the fixed front rim.
struct HoleArt {
    mound: &'static [&'static str],
    mole: &'static [&'static str],
    front: &'static str,
}

const HOLE_ART: &[HoleArt] = &[
    HoleArt {
        mound: &[
            r"/‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾\",
            r"/: . : . : . : . : . : . :\",
            r"/ . : . : . : . : . : . : . \",
            r"/. : . : . : . : . : . : . : .\",
            r"/ : . : . : . : . : . : . : . : \",
            r"/.:.:.:(___________________):.:.:.\",
        ],
        mole: &[
            r"()‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾()",
            r"/                 \",
            r"|                 |",
            r"|    o       o    |",
            r"|                 |",
            r"|        ^        |",
            r"|        ω        |",
            r"\               /",
            r"|               |",
            r"/               \",
            r"(uuuuu)       (uuuuu)",
        ],
        front: r"\_: . : . : . : . : . : . : . :_/",
    },
    HoleArt {
        mound: &[
            r"/‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾‾\",
            r"/ : . : . : . : . : \",
            r"/: . : . : . : . : . :\",
            r"/ . : . : . : . : . : . \",
            r"/.:.:(_______________):.:.\",
        ],
        mole: &[
            r"()‾‾‾‾‾‾‾‾‾‾‾()",
            r"/             \",
            r"|   o     o   |",
            r"|             |",
            r"|      ^      |",
            r"|      ω      |",
            r"\           /",
            r"/           \",
            r"(uuuu)     (uuuu)",
        ],
        front: r"\_: . : . : . : . : . :_/",
    },
    HoleArt {
        mound: &[
            r"/‾‾‾‾‾‾‾‾‾‾‾‾‾\",
            r"/.: . : . : . :.\",
            r"/.:. . . : . . .:.\",
            r"/.:.(___________).:.\",
        ],
        mole: &[
            "()‾‾‾‾‾‾‾()",
            r"/         \",
            "|  o   o  |",
            "|    ^    |",
            r"\   ω   /",
            r"/       \",
            "(uuu)   (uuu)",
        ],
        front: r"\_: . : . : . : ._/",
    },
    HoleArt {
        mound: &[r"/‾‾‾‾‾‾‾‾‾‾‾\", r"/.: . : . : .:\", r"/.:.(_______).:.\"],
        mole: &[
            "()‾‾‾‾‾()",
            r"/       \",
            "| o ^ o |",
            r"\  ω  /",
            "(uu) (uu)",
        ],
        front: r"\_: . : . : ._/",
    },
    HoleArt {
        mound: &[r"/‾‾‾‾‾‾‾‾‾\", r"/.(_______).\"],
        mole: &["()‾‾‾()", "(o ^ o)", "(uu) (uu)"],
        front: r"\_:.:.:.:_/",
    },
    HoleArt {
        mound: &[r"/‾‾‾‾‾‾‾\", r"/.(_____).\"],
        mole: &["()‾()", "(o^o)", "(u) (u)"],
        front: r"\_:.:.:_/",
    },
    HoleArt {
        mound: &[r"/‾‾‾‾‾‾‾‾‾\", r"/.(_______).\"],
        mole: &["()‾‾‾()", "(u o^o u)"],
        front: r"\_:.:.:.:_/",
    },
    HoleArt {
        mound: &[r"/‾‾‾‾‾\", r"/.(___).\"],
        mole: &["()‾()", "(o^o)"],
        front: r"\_:.:_/",
    },
    HoleArt {
        mound: &[r"/‾‾‾‾‾‾‾\", r"/(_______)\"],
        mole: &["()‾‾‾()", "(u o^o u)"],
        front: "",
    },
    HoleArt {
        mound: &[r"/‾‾‾\", r"/(___)\"],
        mole: &["()‾()", "(o^o)"],
        front: "",
    },
    HoleArt {
        mound: &["(_______)"],
        mole: &[" o ^ o "],
        front: "",
    },
    HoleArt {
        mound: &["(___)"],
        mole: &["o^o"],
        front: "",
    },
    HoleArt {
        mound: &["(_)"],
        mole: &["M"],
        front: "",
    },
];

// smallest gap between neighboring holes, in columns
const MIN_GAP: u16 = 2;

const TINY_HOLE_ART: HoleArt = HoleArt {
    mound: &["○"],
    mole: &["●"],
    front: "",
};

impl HoleArt {
    fn for_space(width: u16, height: u16) -> &'static Self {
        HOLE_ART
            .iter()
            .find(|art| art.width() + MIN_GAP <= width && art.height() <= height)
            .unwrap_or(&TINY_HOLE_ART)
    }

    fn width(&self) -> u16 {
        self.mound.last().unwrap().chars().count() as u16
    }

    fn head_width(&self) -> u16 {
        self.mole[0].chars().count() as u16
    }

    fn height(&self) -> u16 {
        self.mole.len() as u16 + u16::from(!self.front.is_empty())
    }

    // What the mole carries when it's leaving, as wide as there's room for beside it. It stands level
    // with the mole's feet.
    fn suitcase(&self) -> &'static [&'static str] {
        match self.width() {
            _ if self.mole.len() == 1 => &["█"],
            0..9 => &["∩", "█"],
            9..13 if self.mole.len() == 2 => &["╭╮", "██"],
            9..17 => &[" ∩ ", "█┃█"],
            17..27 => &[" ╭╮ ", "█┃┃█"],
            27..35 => &[" ╭─╮ ", "█┃█┃█", "█┃█┃█"],
            _ => &["  ╭─╮  ", "█┃███┃█", "█┃███┃█", "█┃███┃█"],
        }
    }

    // a line shows once it's at least half way out, so rising & sinking mirror each other
    fn visible_lines(&self, mole_height: f32) -> usize {
        (mole_height * self.mole.len() as f32).round() as usize
    }

    fn draw(&self, buf: &mut Buffer, x: u16, opening: u16, visible: usize, look: MoleLook) {
        let ground = |c| match c {
            '/' | '\\' | '‾' => GRASS,
            _ => DIRT,
        };
        for (dy, row) in self.mound.iter().rev().enumerate() {
            draw_row(buf, x, opening - dy as u16, row, ground);
        }
        // Anchor the visible prefix at the opening so the ears appear first.
        let (fur, face) = match look {
            MoleLook::Unhurt => (FUR, FACE),
            MoleLook::Wincing => (WINCING_FUR, WINCING_FACE),
            MoleLook::Injured => (INJURED_FUR, FACE),
            MoleLook::Whacked { .. } => (WHACKED_FUR, WHACKED_FACE),
            // too small to have a head to put it on
            MoleLook::InSaucepan if self.mole.len() == 1 => (BLADE, FACE),
            MoleLook::Blinking
            | MoleLook::Asleep { .. }
            | MoleLook::InSaucepan
            | MoleLook::Smug => (FUR, FACE),
        };
        for (dy, row) in self.mole.iter().take(visible).rev().enumerate() {
            let row = with_expression(row, look);
            draw_row(buf, x, opening - dy as u16, &row, |c| match c {
                '~' => BLACK_EYE,
                'o' | '^' | 'ω' | '>' | '<' | 'O' | 'x' | 'U' | '-' | 'ò' | 'ó' | '¬' => face,
                _ => fur,
            });
        }
        if !self.front.is_empty() {
            draw_row(buf, x, opening + 1, self.front, |c| match c {
                '_' => GRASS,
                _ => ground(c),
            });
        }
    }
}

// swap the eyes & mouth in a row of mole art to suit how the mole is taking it
fn with_expression(row: &str, look: MoleLook) -> String {
    let (eyes, mouth) = match look {
        MoleLook::Unhurt => (['o', 'o'], 'ω'),
        MoleLook::Wincing => (['>', '<'], 'O'),
        MoleLook::Injured => (['o', '~'], 'ω'),
        MoleLook::Whacked { .. } => (['x', 'x'], 'U'),
        MoleLook::Blinking => (['-', '-'], 'ω'),
        MoleLook::Asleep { .. } => (['-', '-'], 'o'),
        MoleLook::InSaucepan => (['ò', 'ó'], 'ω'),
        MoleLook::Smug => (['¬', '¬'], 'ω'),
    };
    let mut eyes = eyes.into_iter();
    row.chars()
        .map(|c| match c {
            'o' => eyes.next().unwrap_or(c),
            'ω' => mouth,
            _ => c,
        })
        .collect()
}

// the eyes & suitcase of a mole that's about to escape, flashing together to catch the player's eye
fn draw_leaving(buf: &mut Buffer, hole: Rect, art: &HoleArt, visible: usize, frame: u32) {
    let opening = hole.y + art.mole.len() as u16 - 1;
    let top = opening + 1 - visible as u16;
    let flash = frame as usize % 2;

    for (y, row) in (top..).zip(&art.mole[..visible]) {
        let left = hole.x + hole.width / 2 - row.chars().count() as u16 / 2;
        for (x, c) in (left..).zip(row.chars()) {
            // the smallest moles have no eyes, so all of them flashes
            if matches!(c, 'o' | 'M' | '●') {
                buf[(x, y)].set_fg(LEAVING_EYES[flash]);
            }
        }
    }
    // there's no room for a suitcase beside the very smallest
    if hole.width > 1 {
        let suitcase = art.suitcase();
        let first_line = art.mole.len() - suitcase.len(); // of the mole's, to be level with
        for (y, row) in (top + first_line as u16..=opening).zip(suitcase) {
            let left = hole.right() - row.chars().count() as u16;
            for (x, c) in (left..).zip(row.chars()).filter(|(_, c)| *c != ' ') {
                let (fg, bg) = match c {
                    '█' => (SUITCASE[flash], Color::Reset),
                    '┃' => (SUITCASE_STRAP[flash], SUITCASE[flash]),
                    _ => (SUITCASE_HANDLE, Color::Reset),
                };
                buf[(x, y)].set_char(c).set_fg(fg).set_bg(bg);
            }
        }
    }
}

// dizzy stars circling a whacked mole's head, and what it was worth
fn draw_send_off(
    buf: &mut Buffer,
    garden: Rect,
    hole: Rect,
    art: &HoleArt,
    frame: u32,
    points: u32,
) {
    let x = hole.x + hole.width / 2;
    let head = Position::new(x, hole.y);
    let mole_width = f32::from(art.head_width());
    let radius = (mole_width / 2.0 + 2.0, 1.0 + f32::from(art.height()) / 12.0);
    if frame >= FIRST_STAR_FRAME {
        for star in 0..NUM_STARS {
            let turn = star as f32 / NUM_STARS as f32 + frame as f32 * STAR_TURN;
            let twinkle = (star + frame).is_multiple_of(2);
            let symbol = if twinkle { '*' } else { '+' };
            let color = STARS[star as usize % STARS.len()];
            whacker_display::draw_around(buf, garden, head, radius, turn, symbol, color);
        }
    }

    if points > 0 {
        draw_caption(buf, garden, hole, &format!("+{points}"), POINTS);
    }
}

// a few words just above a mole, or as close as the edges of the garden allow
fn draw_caption(buf: &mut Buffer, garden: Rect, hole: Rect, text: &str, color: Color) {
    let width = text.len() as u16;
    if width <= garden.width {
        let left = (hole.x + hole.width / 2)
            .saturating_sub(width / 2)
            .clamp(garden.x, garden.right() - width);
        let y = hole.y.saturating_sub(1).max(garden.y);
        buf.set_string(left, y, text, Style::new().fg(color).bold());
    }
}

fn draw_row(buf: &mut Buffer, x: u16, y: u16, row: &str, color: impl Fn(char) -> Color) {
    let left = x - row.chars().count() as u16 / 2;
    for (i, c) in row.chars().enumerate() {
        buf[(left + i as u16, y)].set_char(c).set_fg(color(c));
    }
}

#[derive(Debug)]
pub struct GameDisplay;

impl GameDisplay {
    pub fn new() -> Self {
        Self
    }

    // draw the board, returning where each hole ended up
    pub fn render(&self, frame: &mut Frame, area: Rect, snapshot: &BoardSnapshot) -> BoardLayout {
        self.draw(frame.buffer_mut(), area, snapshot)
    }

    // the same, for anything else with holes & moles in it
    pub fn draw(&self, buf: &mut Buffer, area: Rect, snapshot: &BoardSnapshot) -> BoardLayout {
        let area = area.intersection(buf.area);
        let mut layout = BoardLayout {
            garden: area,
            ..BoardLayout::default()
        };
        if area.is_empty() {
            return layout;
        }
        let (columns, rows) = board_size(snapshot);
        let art = HoleArt::for_space(area.width / columns, area.height / rows);
        let radius = art.width() / 2;
        // Work in half cells for the shorter rows, rounding only at the end.
        let offset = |length: u16, half_cells: u16, count: u16| {
            (u32::from(length) * u32::from(half_cells) / (2 * u32::from(count))) as u16
        };
        let center_x = |pos_x| area.x + offset(area.width, pos_x + 1, columns);
        for (i, hole) in snapshot.holes.iter().enumerate() {
            let x = center_x(hole.pos_x).min(area.right() - 1 - radius);
            let y = area.y + offset(area.height, 2 * hole.pos_y + 1, rows);
            let top = y - art.height() / 2;
            let opening = top + art.mole.len() as u16 - 1;

            // Join the grass to the previous mound without crossing either rim.
            let previous = snapshot.holes[..i].last();
            if let Some(previous) = previous.filter(|other| other.pos_y == hole.pos_y)
                && art.mound.len() > 1
            {
                let gap = center_x(previous.pos_x) + radius + 1..x - radius;
                for (i, col) in gap.enumerate() {
                    let blade = if i % 3 == 1 { 'v' } else { '_' };
                    buf[(col, opening)].set_char(blade).set_fg(GRASS);
                }
            }
            let visible = art.visible_lines(hole.mole_height);
            art.draw(buf, x, opening, visible, hole.mole_look);
            layout
                .holes
                .push(Rect::new(x - radius, top, art.width(), art.height()));
        }

        // everything below goes on top of all the holes
        for (hole, &hole_area) in snapshot.holes.iter().zip(&layout.holes) {
            let visible = art.visible_lines(hole.mole_height);
            if let Some(frame) = hole.leaving.filter(|_| visible > 0) {
                draw_leaving(buf, hole_area, art, visible, frame);
            }
        }
        if let Some(whacker) = &snapshot.whacker {
            if let Some(hole) = layout.hole_at(whacker.mouse) {
                light_up(buf, layout.holes[hole]);
            }
            whacker_display::draw(buf, area, whacker, art.width());
        }
        for (i, (hole, &hole_area)) in snapshot.holes.iter().zip(&layout.holes).enumerate() {
            let visible = art.visible_lines(hole.mole_height) as u16;
            let head = Rect {
                x: hole_area.x + radius - art.head_width() / 2,
                y: hole_area.y + art.mole.len() as u16 - visible,
                width: art.head_width(),
                height: visible,
            };
            match hole.mole_look {
                MoleLook::Whacked { frame } => {
                    draw_send_off(buf, area, hole_area, art, frame, snapshot.points_per_whack);
                }
                MoleLook::Asleep { frame } if visible > 0 => draw_snores(buf, area, head, frame),
                MoleLook::InSaucepan if visible > 0 && art.mole.len() > 1 => {
                    let base = draw_saucepan(buf, area, hole_area, head);
                    layout.saucepans.extend(base.map(|base| (i, base)));
                }
                _ => {}
            }
        }
        for (hole, &hole_area) in snapshot.holes.iter().zip(&layout.holes) {
            if let Some(frame) = hole.flying_saucepan {
                draw_flying_saucepan(buf, area, hole_area, frame);
                // its reward goes in the same place
                if !matches!(hole.mole_look, MoleLook::Whacked { .. }) {
                    draw_caption(buf, area, hole_area, CLANG, CLANG_COLOR);
                }
            }
        }
        layout
    }
}

// Zs drifting up from a sleeping mole, one more with every frame
fn draw_snores(buf: &mut Buffer, garden: Rect, head: Rect, frame: u32) {
    for (i, z) in ['z', 'Z', 'z'].into_iter().take(frame as usize).enumerate() {
        let i = i as u16;
        let position = Position::new(head.x.wrapping_sub(2 + 2 * i), (head.y + 1).wrapping_sub(i));
        if garden.contains(position) {
            buf[position].set_char(z).set_fg(SNORE);
        }
    }
}

// a saucepan worn upside down between the ears, in the same steel as the spade, returning where its
// base is, unless there's no room for that above the mole
fn draw_saucepan(buf: &mut Buffer, garden: Rect, hole: Rect, head: Rect) -> Option<Rect> {
    let (left, right) = (head.x + 1, head.right() - 1);
    for x in left..right {
        let color = if x == left + 1 { BLADE_SHINE } else { BLADE };
        buf[(x, head.y)].set_char('█').set_fg(color);
    }
    for x in head.x.saturating_sub(head.width / 2).max(hole.x)..head.x {
        buf[(x, head.y)].set_char('▀').set_fg(SHAFT);
    }
    if head.y == garden.y {
        return None;
    }
    let base = Rect::new(left + 1, head.y - 1, right - left - 2, 1);
    for position in base.positions() {
        buf[position].set_char('▄').set_fg(BLADE_EDGE);
    }
    Some(base)
}

// a saucepan knocked off a mole, tumbling away to the left in an arc; like the spade, it's drawn in
// square pixels, two to a cell, so that it can turn
pub fn draw_flying_saucepan(buf: &mut Buffer, garden: Rect, hole: Rect, frame: u32) {
    let (hole_width, hole_height) = (f32::from(hole.width), 2.0 * f32::from(hole.height));
    // half its width & height, and the length of its handle
    let radius = (hole_width / 5.0).max(1.5);
    let depth = (radius * 0.6).max(1.0);
    let handle = radius * 1.4;

    let progress = (frame + 1) as f32 / SAUCEPAN_FRAMES as f32;
    let x = f32::from(hole.x) + hole_width * (0.5 - SAUCEPAN_DISTANCE * progress);
    let rise = hole_height * (2.4 * progress - 3.0 * progress * progress);
    let y = 2.0 * f32::from(hole.y) + 1.0 - rise;
    let (sin, cos) = (-progress * SAUCEPAN_TURNS * TAU).sin_cos();

    let color_at = |pixel_x: f32, pixel_y: f32| {
        let (right, down) = (pixel_x - x, pixel_y - y);
        let along = right * cos + down * sin;
        let across = down * cos - right * sin;
        if along.abs() < radius && across.abs() < depth {
            // the base is on top while it's worn
            Some(if across < 0.5 - depth {
                BLADE_EDGE
            } else if along < 1.0 - radius {
                BLADE_SHINE
            } else {
                BLADE
            })
        } else if (-radius - handle..=-radius).contains(&along) && across.abs() <= 0.5 {
            Some(SHAFT)
        } else {
            None
        }
    };
    for position in garden.positions() {
        let (left, top) = (f32::from(position.x) + 0.5, 2.0 * f32::from(position.y));
        let (symbol, fg, bg) = match (color_at(left, top + 0.5), color_at(left, top + 1.5)) {
            (Some(top), Some(bottom)) => ('▀', top, bottom),
            (Some(top), None) => ('▀', top, Color::Reset),
            (None, Some(bottom)) => ('▄', bottom, Color::Reset),
            (None, None) => continue,
        };
        buf[position].set_char(symbol).set_fg(fg).set_bg(bg);
    }
}

// show which hole a click would land on
pub fn light_up(buf: &mut Buffer, hole: Rect) {
    for position in hole.positions() {
        let cell = &mut buf[position];
        match cell.fg {
            GRASS => cell.set_fg(AIMED_GRASS),
            DIRT => cell.set_fg(AIMED_DIRT),
            _ => cell,
        };
    }
}

// how many columns & rows of holes the board has, counting an empty board as 1x1
fn board_size(snapshot: &BoardSnapshot) -> (u16, u16) {
    let holes = &snapshot.holes;
    let columns = holes.iter().map(|h| h.pos_x / 2 + 1).max().unwrap_or(1);
    let rows = holes.iter().map(|h| h.pos_y + 1).max().unwrap_or(1);
    (columns, rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::{SAUCEPAN_FRAMES, WHACKED_FRAMES};
    use crate::config::GameConfig;
    use crate::game::{GAME_TICK_DURATION_IN_MILLIS, MAX_HOLES, MIN_HOLES, init_holes};
    use crate::message_format::{HoleSnapshot, WhackerSnapshot};
    use crate::mole::{Mole, MoleStage};
    use ratatui::{Terminal, backend::TestBackend};
    use std::time::{Duration, Instant};

    // inside of the Garden panel's border on an 80x24 terminal
    const GARDEN: Rect = Rect::new(0, 0, 46, 14);

    fn board(num_holes: u64, mole_height: impl Fn(usize) -> f32) -> BoardSnapshot {
        let holes = init_holes(num_holes)
            .iter()
            .enumerate()
            .map(|(i, h)| HoleSnapshot {
                pos_x: h.pos_x,
                pos_y: h.pos_y,
                mole_height: mole_height(i),
                ..HoleSnapshot::default()
            })
            .collect();
        BoardSnapshot {
            holes,
            ..BoardSnapshot::default()
        }
    }

    // draw a board filling a panel, returning one string per line
    fn draw(panel: Rect, snapshot: &BoardSnapshot) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(panel.width, panel.height)).unwrap();
        terminal
            .draw(|frame| {
                GameDisplay::new().render(frame, panel, snapshot);
            })
            .unwrap();
        let text = terminal.backend().to_string();
        text.lines()
            .map(|line| line.trim_matches('"').trim_end().to_string())
            .collect()
    }

    fn count(lines: &[String], symbols: &[char]) -> u64 {
        let all_chars = lines.iter().flat_map(|line| line.chars());
        all_chars.filter(|c| symbols.contains(c)).count() as u64
    }

    #[test]
    fn default_board_is_staggered_with_moles_popping_out_of_holes() {
        let lines = draw(
            GARDEN,
            &board(8, |i| if i == 0 || i == 3 { 1.0 } else { 0.0 }),
        );

        assert_eq!(
            lines,
            [
                "    ()‾‾‾()",
                r"  /‾(o ^ o)‾\     /‾‾‾‾‾‾‾‾‾\    /‾‾‾‾‾‾‾‾‾\",
                r" /.(uu) (uu).\_v_/.(_______).\_v/.(_______).\",
                r"  \_:.:.:.:_/     \_:.:.:.:_/    \_:.:.:.:_/",
                "",
                "            ()‾‾‾()",
                r"          /‾(o ^ o)‾\    /‾‾‾‾‾‾‾‾‾\",
                r"         /.(uu) (uu).\_v/.(_______).\",
                r"          \_:.:.:.:_/    \_:.:.:.:_/",
                "",
                r"  /‾‾‾‾‾‾‾‾‾\     /‾‾‾‾‾‾‾‾‾\    /‾‾‾‾‾‾‾‾‾\",
                r" /.(_______).\_v_/.(_______).\_v/.(_______).\",
                r"  \_:.:.:.:_/     \_:.:.:.:_/    \_:.:.:.:_/",
                "",
            ]
        );
    }

    #[test]
    fn large_garden_has_colored_moles_and_continuous_grass() {
        let mut terminal = Terminal::new(TestBackend::new(70, 25)).unwrap();
        terminal
            .draw(|frame| {
                GameDisplay::new().render(frame, frame.area(), &board(8, |_| 1.0));
            })
            .unwrap();
        let buf = terminal.backend().buffer();
        assert_eq!(buf[(11, 3)].fg, FACE);
        assert_eq!(buf[(6, 6)].fg, FUR);
        assert_eq!(buf[(2, 6)].fg, DIRT);
        for x in 21..=25 {
            assert_eq!(buf[(x, 6)].fg, GRASS);
        }
        assert_eq!(
            buf.content
                .iter()
                .filter(|cell| cell.symbol() == "ω")
                .count(),
            8
        );
    }

    #[test]
    fn each_size_fits_its_bounds_and_reveals_the_mole_from_the_top() {
        for art in HOLE_ART.iter().chain([&TINY_HOLE_ART]) {
            let area = Rect::new(0, 0, art.width(), art.height());
            let x = area.width / 2;
            let opening = art.mole.len() as u16 - 1;
            let mut empty = Buffer::empty(area);
            art.draw(&mut empty, x, opening, 0, MoleLook::Unhurt);
            for visible in 1..=art.mole.len() {
                let mut buf = Buffer::empty(area);
                art.draw(&mut buf, x, opening, visible, MoleLook::Unhurt);
                let top = opening + 1 - visible as u16;
                let row: String = (0..area.width)
                    .map(|col| buf[(col, top)].symbol())
                    .collect();
                assert!(row.contains(art.mole[0]));
                for y in (0..top).chain(opening + 1..area.height) {
                    for col in 0..area.width {
                        assert_eq!(buf[(col, y)], empty[(col, y)]);
                    }
                }
            }
        }
    }

    #[test]
    fn partly_raised_mole_is_covered_by_the_front_of_the_mound() {
        let front = r"  \_:.:.:.:_/";
        for (height, back, opening) in [
            (0.0, r"  /‾‾‾‾‾‾‾‾‾\", r" /.(_______).\"),
            (0.4, r"  /‾‾‾‾‾‾‾‾‾\", r" /.(()‾‾‾()).\"),
            (0.7, r"  /‾()‾‾‾()‾\", r" /.((o ^ o)).\"),
        ] {
            let lines = draw(Rect::new(0, 0, 15, 4), &board(1, |_| height));

            assert_eq!(lines, ["", back, opening, front], "height {height}");
        }
    }

    #[test]
    fn lines_show_once_they_are_half_way_out() {
        let art = HOLE_ART.iter().find(|art| art.mole.len() == 2).unwrap();

        let lines = [0.0, 0.2, 0.3, 0.7, 0.8, 1.0].map(|height| art.visible_lines(height));

        assert_eq!(lines, [0, 0, 1, 1, 2, 2]);
    }

    #[test]
    fn every_size_moves_one_line_at_a_time_evenly() {
        let tick = Duration::from_millis(GAME_TICK_DURATION_IN_MILLIS);
        for art in HOLE_ART.iter().chain([&TINY_HOLE_ART]) {
            for before in [MoleStage::Down, MoleStage::Up] {
                let config = GameConfig::default();
                let mut mole = Mole {
                    stage: before,
                    ..Mole::new(&config, Instant::now(), &mut rand::make_rng())
                };
                mole.update(mole.stage_ends_at);
                let (start, end) = (mole.stage_started_at, mole.stage_ends_at);
                let mut lines = art.visible_lines(mole.height);
                let mut changes = vec![];

                let mut now = start;
                while now < end {
                    now += tick;
                    mole.update(now);
                    let new_lines = art.visible_lines(mole.height);
                    assert!(new_lines.abs_diff(lines) <= 1, "skipped a line");
                    if new_lines != lines {
                        changes.push(now);
                    }
                    lines = new_lines;
                }

                assert_eq!(changes.len(), art.mole.len());
                let line_time = (end - start) / art.mole.len() as u32;
                for pair in changes.windows(2) {
                    assert!((pair[1] - pair[0]).abs_diff(line_time) <= tick);
                }
            }
        }
    }

    #[test]
    fn every_supported_count_has_spaced_out_mounds_at_80_by_24() {
        for num_holes in MIN_HOLES..=MAX_HOLES {
            let (columns, rows) = board_size(&board(num_holes, |_| 0.0));
            let (width, height) = (GARDEN.width / columns, GARDEN.height / rows);

            let art = HoleArt::for_space(width, height);

            assert!(art.mound.len() > 1, "{num_holes} holes have no mounds");
            assert!(art.width() + 2 <= width, "{num_holes} holes are cramped");
        }
    }

    #[test]
    fn default_board_scales_to_leave_small_gaps() {
        // the Garden on 80x24, 100x30, 120x40, 160x50 & 200x60 terminals
        for (width, height) in [(46, 14), (58, 18), (70, 25), (94, 32), (118, 39)] {
            let (columns, rows) = board_size(&board(8, |_| 0.0));

            let art = HoleArt::for_space(width / columns, height / rows);

            let gap = width / columns - art.width();
            assert!((2..=4).contains(&gap), "{width}x{height} has gaps of {gap}");
        }
    }

    #[test]
    fn crowded_mounds_are_joined_by_grass() {
        let lines = draw(GARDEN, &board(20, |_| 0.0));

        assert!(lines[1].contains(r"(___)\_v/(___)"), "{:?}", lines[1]);
    }

    #[test]
    fn every_hole_is_drawn_whole_at_every_supported_count() {
        for num_holes in MIN_HOLES..=MAX_HOLES {
            let empty = draw(GARDEN, &board(num_holes, |_| 0.0));
            assert_eq!(count(&empty, &[')', '○']), num_holes);
            assert_eq!(count(&empty, &['^', 'M', '●']), 0);

            let raised = draw(GARDEN, &board(num_holes, |_| 1.0));
            assert_eq!(count(&raised, &['^', 'M', '●']), num_holes);
        }
    }

    #[test]
    fn each_mole_is_drawn_inside_the_area_reported_for_its_hole() {
        let draw_cells = |snapshot: &BoardSnapshot| {
            let mut terminal =
                Terminal::new(TestBackend::new(GARDEN.width, GARDEN.height)).unwrap();
            let mut layout = BoardLayout::default();
            terminal
                .draw(|frame| layout = GameDisplay::new().render(frame, GARDEN, snapshot))
                .unwrap();
            (layout, terminal.backend().buffer().clone())
        };

        for num_holes in MIN_HOLES..=MAX_HOLES {
            let (_, empty) = draw_cells(&board(num_holes, |_| 0.0));
            for raised in 0..num_holes as usize {
                let snapshot = board(num_holes, |i| if i == raised { 1.0 } else { 0.0 });

                let (layout, drawn) = draw_cells(&snapshot);

                let changes = empty.diff(&drawn);
                assert!(!changes.is_empty());
                for (x, y, _) in changes {
                    assert_eq!(layout.hole_at((x, y).into()), Some(raised));
                }
            }
        }
    }

    const LOOKS: [MoleLook; 5] = [
        MoleLook::InSaucepan,
        MoleLook::Unhurt,
        MoleLook::Wincing,
        MoleLook::Injured,
        MoleLook::Whacked { frame: 2 },
    ];

    fn draw_buffer(panel: Rect, snapshot: &BoardSnapshot) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(panel.width, panel.height)).unwrap();
        terminal
            .draw(|frame| {
                GameDisplay::new().render(frame, panel, snapshot);
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn every_way_a_mole_can_take_it_looks_different_at_every_size() {
        for art in HOLE_ART.iter().chain([&TINY_HOLE_ART]) {
            let panel = Rect::new(0, 0, art.width() + MIN_GAP, art.height());
            let pictures = LOOKS.map(|look| {
                let mut snapshot = board(1, |_| 1.0);
                snapshot.holes[0].mole_look = look;
                draw_buffer(panel, &snapshot)
            });

            for (i, picture) in pictures.iter().enumerate() {
                assert!(!pictures[..i].contains(picture), "{:?}", LOOKS[i]);
            }
        }
    }

    #[test]
    fn moles_wince_get_a_black_eye_and_are_knocked_out() {
        for (look, face) in [
            (MoleLook::Unhurt, "(o ^ o)"),
            (MoleLook::Wincing, "(> ^ <)"),
            (MoleLook::Injured, "(o ^ ~)"),
            (MoleLook::Whacked { frame: 2 }, "(x ^ x)"),
        ] {
            let mut snapshot = board(8, |_| 1.0);
            snapshot.holes[3].mole_look = look;

            let lines = draw(GARDEN, &snapshot);

            assert!(lines[6].contains(face), "{look:?}: {}", lines[6]);
            assert!(lines[1].matches("(o ^ o)").count() == 3, "others are fine");
        }
    }

    #[test]
    fn the_start_screens_moles_are_told_apart_by_more_than_their_labels() {
        for panel in [Rect::new(0, 0, 80, 10), Rect::new(0, 0, 60, 6)] {
            let looks = [
                MoleLook::Unhurt,
                MoleLook::Blinking,
                MoleLook::Asleep { frame: 1 },
                MoleLook::Asleep { frame: 2 },
                MoleLook::InSaucepan,
                MoleLook::Smug,
            ];
            let pictures = looks.map(|look| {
                let mut snapshot = board(1, |_| 1.0);
                snapshot.holes[0].mole_look = look;
                draw_buffer(panel, &snapshot)
            });
            for (i, picture) in pictures.iter().enumerate() {
                assert!(!pictures[..i].contains(picture), "{:?}", looks[i]);
            }
        }
    }

    fn is_steel(cell: &ratatui::buffer::Cell) -> bool {
        [BLADE, BLADE_SHINE, BLADE_EDGE, SHAFT].contains(&cell.fg)
    }

    // a board with one mole up, in its saucepan
    fn board_with_saucepan(num_holes: u64, raised: usize) -> BoardSnapshot {
        let mut snapshot = board(num_holes, |i| if i == raised { 1.0 } else { 0.0 });
        snapshot.holes[raised].mole_look = MoleLook::InSaucepan;
        snapshot
    }

    #[test]
    fn a_saucepan_can_be_seen_and_clicked_wherever_its_mole_comes_up() {
        for panel in [GARDEN, Rect::new(0, 0, 70, 25), Rect::new(0, 0, 118, 39)] {
            for num_holes in MIN_HOLES..=MAX_HOLES {
                for raised in 0..num_holes as usize {
                    let snapshot = board_with_saucepan(num_holes, raised);
                    let mut buf = Buffer::empty(panel);

                    let layout = GameDisplay::new().draw(&mut buf, panel, &snapshot);

                    let pan: Vec<_> = panel.positions().filter(|p| is_steel(&buf[*p])).collect();
                    assert!(pan.len() >= 3, "{raised}/{num_holes}: {pan:?}");
                    for position in pan {
                        assert_eq!(layout.hole_at(position), Some(raised), "{num_holes}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_saucepan_takes_no_clicks_from_the_moles_around_it() {
        for panel in [GARDEN, Rect::new(0, 0, 70, 25), Rect::new(0, 0, 118, 39)] {
            for num_holes in MIN_HOLES..=MAX_HOLES {
                let mut snapshot = board(num_holes, |_| 1.0);
                let mut buf = Buffer::empty(panel);
                let without = GameDisplay::new().draw(&mut buf, panel, &snapshot);
                for hole in &mut snapshot.holes {
                    hole.mole_look = MoleLook::InSaucepan;
                }
                let layout = GameDisplay::new().draw(&mut buf, panel, &snapshot);

                for position in panel.positions().filter(|p| !is_steel(&buf[*p])) {
                    assert_eq!(
                        layout.hole_at(position),
                        without.hole_at(position),
                        "{num_holes} holes at {position}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_saucepan_never_hides_the_face_under_it() {
        for art in HOLE_ART.iter().filter(|art| art.mole.len() > 1) {
            let panel = Rect::new(0, 0, art.width() + MIN_GAP, art.height());
            let lines = draw(panel, &board_with_saucepan(1, 0));

            assert_eq!(count(&lines, &['ò', 'ó', '^']), 3, "{lines:?}");
        }
    }

    #[test]
    fn a_knocked_off_saucepan_flies_clear_of_the_mole_and_stays_in_the_garden() {
        for (width, height) in [(46, 14), (70, 25), (118, 39), (3, 3)] {
            let garden = Rect::new(5, 5, width, height);
            let draw_frame = |flying_saucepan| {
                let mut snapshot = board(8, |_| 1.0);
                snapshot.holes[3].flying_saucepan = flying_saucepan;
                let mut buf = Buffer::empty(Rect::new(0, 0, width + 10, height + 10));
                GameDisplay::new().draw(&mut buf, garden, &snapshot);
                buf
            };
            let still = draw_frame(None);
            let mut pictures = vec![];
            for frame in 0..SAUCEPAN_FRAMES {
                let buf = draw_frame(Some(frame));
                for (x, y, _) in still.diff(&buf) {
                    assert!(garden.contains((x, y).into()), "{x}/{y}");
                }
                assert!(width == 3 || !pictures.contains(&buf), "frame {frame}");
                pictures.push(buf);
            }
        }
    }

    // a board with one mole up, on its way out for good
    fn board_with_suitcase(num_holes: u64, raised: usize, frame: u32) -> BoardSnapshot {
        let mut snapshot = board(num_holes, |i| if i == raised { 1.0 } else { 0.0 });
        snapshot.holes[raised].leaving = Some(frame);
        snapshot
    }

    #[test]
    fn only_the_eyes_and_suitcase_flash_on_a_last_pop_up_at_every_size() {
        for art in HOLE_ART.iter().chain([&TINY_HOLE_ART]) {
            let panel = Rect::new(0, 0, art.width() + MIN_GAP, art.height() + 1);
            let plain = draw_buffer(panel, &board(1, |_| 1.0));
            let pictures =
                [0, 1].map(|frame| draw_buffer(panel, &board_with_suitcase(1, 0, frame)));

            // the smallest moles have no eyes, so all of them flashes
            let is_eye = |p: &Position| ["o", "M", "●"].contains(&plain[*p].symbol());
            let is_suitcase = |p: &Position| "█┃".contains(pictures[0][*p].symbol());
            let (mut eyes, mut suitcase) = (0, 0);
            for p in panel.positions() {
                let [on, off] = [0, 1].map(|i| &pictures[i][p]);
                if is_eye(&p) {
                    eyes += 1;
                    assert_ne!(on.fg, off.fg, "eye at {p}, {} wide", art.width());
                    assert_eq!(on.symbol(), plain[p].symbol());
                } else if is_suitcase(&p) {
                    suitcase += 1;
                    assert_ne!(on.fg, off.fg, "suitcase at {p}, {} wide", art.width());
                } else {
                    assert_eq!(on, off, "{p}, {} wide", art.width());
                    let is_handle = "∩╭─╮".contains(on.symbol());
                    assert!(is_handle || *on == plain[p], "{p}, {} wide", art.width());
                }
            }
            let has_eyes = art.width() > 3;
            assert_eq!(eyes, if has_eyes { 2 } else { 1 });
            assert_eq!(suitcase > 0, art.width() > 1);
        }
    }

    #[test]
    fn a_black_eye_flashes_but_a_sleeping_moles_mouth_does_not() {
        for (look, eyes, mouth) in [
            (MoleLook::Injured, ["o", "~"], "ω"),
            (MoleLook::Asleep { frame: 0 }, ["-", "-"], "o"),
        ] {
            let pictures = [0, 1].map(|frame| {
                let mut snapshot = board_with_suitcase(1, 0, frame);
                snapshot.holes[0].mole_look = look;
                draw_buffer(GARDEN, &snapshot)
            });
            let flashing: Vec<_> = GARDEN
                .positions()
                .filter(|p| pictures[0][*p] != pictures[1][*p])
                .map(|p| pictures[0][p].symbol())
                .filter(|symbol| !"█┃".contains(symbol))
                .collect();
            assert_eq!(flashing, eyes, "and not the {mouth}");
        }
    }

    #[test]
    fn a_suitcase_is_part_of_the_hole_it_belongs_to() {
        for panel in [GARDEN, Rect::new(0, 0, 70, 25), Rect::new(0, 0, 118, 39)] {
            for num_holes in MIN_HOLES..=MAX_HOLES {
                for raised in 0..num_holes as usize {
                    let mut buf = Buffer::empty(panel);
                    let snapshot = board_with_suitcase(num_holes, raised, 0);
                    let layout = GameDisplay::new().draw(&mut buf, panel, &snapshot);

                    let is_suitcase = |p: &Position| buf[*p].symbol() == "█";
                    let suitcase: Vec<_> = panel.positions().filter(is_suitcase).collect();
                    assert!(!suitcase.is_empty(), "{raised}/{num_holes}");
                    for position in suitcase {
                        assert_eq!(layout.hole_at(position), Some(raised), "{num_holes}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_suitcase_stays_in_the_garden_and_goes_when_the_mole_does() {
        for (width, height) in [(46, 14), (70, 25), (118, 39), (3, 3), (1, 1)] {
            let garden = Rect::new(5, 5, width, height);
            let mut snapshot = board(8, |_| 1.0);
            for hole in &mut snapshot.holes {
                hole.leaving = Some(0);
            }
            let mut buf = Buffer::empty(Rect::new(0, 0, width + 10, height + 10));
            GameDisplay::new().draw(&mut buf, garden, &snapshot);
            for position in buf.area.positions().filter(|p| !garden.contains(*p)) {
                assert_eq!(buf[position], Default::default(), "{position}");
            }

            for hole in &mut snapshot.holes {
                hole.mole_height = 0.0;
            }
            let mut buf = Buffer::empty(garden);
            GameDisplay::new().draw(&mut buf, garden, &snapshot);
            assert!(!buf.content.iter().any(|cell| cell.symbol() == "█"));
        }
    }

    #[test]
    fn a_whacked_mole_worth_nothing_does_not_say_so() {
        let mut snapshot = board(1, |_| 1.0);
        snapshot.holes[0].mole_look = MoleLook::Whacked { frame: 0 };

        assert_eq!(count(&draw(GARDEN, &snapshot), &['+']), 0);
    }

    #[test]
    fn a_whacked_mole_shows_the_points_it_was_worth_at_every_count() {
        for num_holes in MIN_HOLES..=MAX_HOLES {
            for whacked in 0..num_holes as usize {
                let mut snapshot = board(num_holes, |_| 1.0);
                snapshot.points_per_whack = 37;
                snapshot.holes[whacked].mole_look = MoleLook::Whacked { frame: 2 };

                let lines = draw(GARDEN, &snapshot);

                assert!(lines.concat().contains("+37"), "{whacked}/{num_holes}");
            }
        }
    }

    #[test]
    fn the_hole_under_the_mouse_lights_up() {
        let mut snapshot = board(8, |_| 0.0);
        let plain = draw_buffer(GARDEN, &snapshot);
        let mouse = (12, 7).into();
        snapshot.whacker = Some(raised_whacker(mouse));

        let aimed = draw_buffer(GARDEN, &snapshot);

        // the left edges of the hole the mouse is over & the one before it
        assert_eq!((plain[(9, 7)].fg, aimed[(9, 7)].fg), (GRASS, AIMED_GRASS));
        assert_eq!((plain[(1, 2)].fg, aimed[(1, 2)].fg), (GRASS, GRASS));
    }

    #[test]
    fn a_raised_whacker_leaves_the_mole_it_is_aimed_at_in_view() {
        for art in HOLE_ART {
            // room to raise it without the edges cutting it off
            let panel = Rect::new(0, 0, art.width() * 3, art.height() * 3);
            let empty = Buffer::empty(panel);
            let (x, opening) = (panel.width / 2, art.height() * 2 - 1);
            let mut plain = empty.clone();
            art.draw(&mut plain, x, opening, art.mole.len(), MoleLook::Unhurt);
            let mouse = Position::new(x, opening + 1 - (art.mole.len() as u16).div_ceil(2));
            let mut buf = plain.clone();

            whacker_display::draw(&mut buf, panel, &raised_whacker(mouse), art.width());

            let is_mole = |p: &Position| [FUR, FACE].contains(&plain[*p].fg);
            let mole: Vec<_> = panel.positions().filter(is_mole).collect();
            let hidden = mole
                .iter()
                .filter(|&&p| plain[p].symbol() != buf[p].symbol());
            assert!(hidden.count() * 5 <= mole.len(), "{}", art.width());
        }
    }

    #[test]
    fn stars_move_around_a_whacked_mole_with_every_frame() {
        let star_spots = |frame| {
            let mut snapshot = board(8, |_| 1.0);
            snapshot.holes[3].mole_look = MoleLook::Whacked { frame };
            let buf = draw_buffer(GARDEN, &snapshot);
            let is_star = |p: &Position| STARS.contains(&buf[*p].fg);
            GARDEN.positions().filter(is_star).collect::<Vec<_>>()
        };

        for frame in FIRST_STAR_FRAME..WHACKED_FRAMES {
            assert!(!star_spots(frame).is_empty(), "frame {frame}");
            assert_ne!(star_spots(frame), star_spots(frame - 1), "frame {frame}");
        }
    }

    #[test]
    fn stars_appear_a_few_frames_after_a_whack_and_stay_in_the_garden() {
        let is_star = |cell: &&ratatui::buffer::Cell| ["*", "+"].contains(&cell.symbol());
        for (width, height) in [(46, 14), (70, 25), (3, 3)] {
            for frame in 0..WHACKED_FRAMES {
                let mut snapshot = board(8, |_| 1.0);
                for hole in &mut snapshot.holes {
                    hole.mole_look = MoleLook::Whacked { frame };
                }
                let garden = Rect::new(5, 5, width, height);
                let mut terminal =
                    Terminal::new(TestBackend::new(width + 10, height + 10)).unwrap();
                terminal
                    .draw(|f| {
                        GameDisplay::new().render(f, garden, &snapshot);
                    })
                    .unwrap();

                let buf = terminal.backend().buffer();
                let outside = |p: &Position| !garden.contains(*p);
                assert!(
                    buf.area
                        .positions()
                        .filter(outside)
                        .all(|p| buf[p].symbol() == " ")
                );
                if width > 3 {
                    let stars = buf.content.iter().filter(is_star).count();
                    // each mole's points start with a + too
                    assert_eq!(stars > 8, frame >= FIRST_STAR_FRAME, "frame {frame}");
                }
            }
        }
    }

    fn raised_whacker(mouse: Position) -> WhackerSnapshot {
        WhackerSnapshot {
            mouse,
            target: mouse,
            lift: 1.0,
            falling: false,
            impact: None,
        }
    }

    #[test]
    fn holes_are_still_drawn_when_rows_outnumber_lines() {
        for (width, height) in [(34, 11), (22, 6), (10, 2), (1, 1)] {
            let lines = draw(Rect::new(0, 0, width, height), &board(MAX_HOLES, |_| 0.0));

            assert!(count(&lines, &[')', '○']) > 0, "{width}x{height} is blank");
        }
    }

    #[test]
    fn board_without_holes_is_blank() {
        let lines = draw(GARDEN, &board(0, |_| 0.0));

        assert!(lines.iter().all(|line| line.is_empty()));
    }
}
