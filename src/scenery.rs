// Scenery - the pieces the start screen & cards are built from: wooden signs, lettering, flowers and
// soil. Like the spade, anything solid is drawn in square pixels, two to a cell using half blocks.

use crate::animation::{
    BLADE_EDGE, DUST, IMPACT_FRAME, IMPACT_FRAMES, PAINT, PETALS, POLLEN, STEM, WOOD, WOOD_DARK,
    WOOD_LIGHT, frame_at,
};
use crate::game_display::DIRT;

use ratatui::{
    buffer::{Buffer, Cell},
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
};

use std::time::Duration;

// part of the screen to draw on; anything outside it is cut off, so things can move in from the edges
pub struct Scene<'a> {
    pub buf: &'a mut Buffer,
    pub area: Rect,
}

impl<'a> Scene<'a> {
    pub fn new(buf: &'a mut Buffer, area: Rect) -> Self {
        let area = area.intersection(buf.area);
        Self { buf, area }
    }

    fn cell(&mut self, x: i32, y: i32) -> Option<&mut Cell> {
        let position = Position::new(x.try_into().ok()?, y.try_into().ok()?);
        self.area
            .contains(position)
            .then(|| &mut self.buf[position])
    }

    // blank out a cell
    pub fn clear(&mut self, x: i32, y: i32, background: Color) {
        if let Some(cell) = self.cell(x, y) {
            cell.reset();
            cell.set_bg(background);
        }
    }

    pub fn clear_all(&mut self, background: Color) {
        for position in self.area.positions() {
            self.clear(position.x.into(), position.y.into(), background);
        }
    }

    // draw a character, leaving the background as it was
    pub fn put(&mut self, x: i32, y: i32, symbol: char, color: Color) {
        if let Some(cell) = self.cell(x, y) {
            cell.set_char(symbol).set_fg(color);
        }
    }

    pub fn text(&mut self, x: i32, y: i32, text: &str, style: Style) {
        for (x, c) in (x..).zip(text.chars()) {
            if let Some(cell) = self.cell(x, y) {
                cell.set_char(c).set_style(style);
            }
        }
    }

    // text in the middle of the scene, or from its left edge if it's too long
    pub fn centered_text(&mut self, y: i32, text: &str, style: Style) {
        let left = i32::from(self.area.x);
        let spare = i32::from(self.area.width) - text.chars().count() as i32;
        self.text(left + spare.max(0) / 2, y, text, style);
    }

    // color in a pixel; there are two to a row, so y is twice what it is for text
    pub fn pixel(&mut self, x: i32, y: i32, color: Color) {
        let Some(cell) = self.cell(x, y.div_euclid(2)) else {
            return;
        };
        let (mut top, mut bottom) = match cell.symbol() {
            "▀" => (cell.fg, cell.bg),
            "▄" => (cell.bg, cell.fg),
            _ => (cell.bg, cell.bg),
        };
        if y.rem_euclid(2) == 0 {
            top = color;
        } else {
            bottom = color;
        }
        // the terminal's own background can only be a background
        let (symbol, fg, bg) = if top == bottom {
            (' ', Color::Reset, top)
        } else if top == Color::Reset {
            ('▄', bottom, top)
        } else {
            ('▀', top, bottom)
        };
        cell.set_char(symbol).set_fg(fg).set_bg(bg);
        cell.modifier = Modifier::empty();
    }

    // pixels from rows of text, wherever there's a '#'
    pub fn picture(&mut self, x: i32, y: i32, rows: &[&str], color: Color) {
        for (y, row) in (y..).zip(rows) {
            for (x, c) in (x..).zip(row.chars()) {
                if c == '#' {
                    self.pixel(x, y, color);
                }
            }
        }
    }
}

// ---- Signs ----

// a painted wooden sign: a heading in big letters over a few lines of writing
pub struct Sign {
    pub heading: String,
    pub heading_color: Color,
    pub lines: [String; 3],
}

impl Sign {
    pub const HEIGHT: u16 = 8; // 3 for the heading & 1 for each edge, as well as the lines
    const MARGIN: u16 = 3;

    pub fn width(&self) -> u16 {
        let lines = self.lines.iter().map(|line| line.chars().count() as u16);
        let widest = lines.chain([lettering_width(&self.heading)]).max();
        widest.unwrap_or(0) + 2 * Self::MARGIN
    }

    pub fn fits(&self, area: Rect) -> bool {
        area.width >= self.width() && area.height >= Self::HEIGHT
    }

    fn left(&self, scene: &Scene) -> i32 {
        i32::from(scene.area.x + scene.area.width.saturating_sub(self.width()) / 2)
    }

    // posts at the outermost of these columns that are behind the sign, or else at its ends
    pub fn posts(&self, scene: &Scene, columns: impl Iterator<Item = u16>, length: u16) -> Posts {
        let (first, last) = (
            self.left(scene) + 1,
            self.left(scene) + i32::from(self.width()) - 2,
        );
        let behind: Vec<i32> = columns
            .map(i32::from)
            .filter(|x| (first..=last).contains(x))
            .collect();
        let columns = match behind[..] {
            [left, .., right] => [left, right],
            _ => [first, last],
        };
        Posts { columns, length }
    }

    // draw it with its top edge on a row, which can be off the scene
    pub fn draw(&self, scene: &mut Scene, top: i32, posts: &Posts) {
        let (left, width) = (self.left(scene), i32::from(self.width()));
        let bottom = top + i32::from(Self::HEIGHT);
        for x in posts.columns {
            for y in 2 * bottom - 1..2 * (bottom + i32::from(posts.length)) {
                scene.pixel(x, y, WOOD_DARK);
            }
        }
        draw_plank(scene, left, top, width, Self::HEIGHT, Wood::NEW);
        for x in [left + 1, left + width - 2] {
            for y in [top + 1, bottom - 2] {
                scene.put(x, y, '•', BLADE_EDGE);
            }
        }

        let heading_width = i32::from(lettering_width(&self.heading));
        let mut x = left + (width - heading_width) / 2;
        for c in self.heading.chars() {
            let letter = small_letter(c);
            scene.picture(x, 2 * (top + 1), &letter, self.heading_color);
            x += letter[0].len() as i32 + 1;
        }
        for (y, line) in (top + 4..).zip(&self.lines) {
            let x = left + (width - line.chars().count() as i32) / 2;
            scene.text(x, y, line, Style::new().fg(PAINT).bold());
        }
    }

    // just the words, for when there isn't room for the sign
    pub fn draw_words(&self, scene: &mut Scene) {
        scene.clear_all(WOOD);
        let words: Vec<&String> = [&self.heading]
            .into_iter()
            .chain(&self.lines)
            .filter(|line| !line.is_empty())
            .collect();
        let spare = scene.area.height.saturating_sub(words.len() as u16);
        for (y, line) in (i32::from(scene.area.y + spare / 2)..).zip(words) {
            scene.centered_text(y, line, Style::new().fg(PAINT).bold());
        }
    }
}

// what holds a sign up
pub struct Posts {
    columns: [i32; 2],
    pub length: u16, // below the sign
}

impl Posts {
    // dust from both of them for a moment after they hit the ground
    pub fn draw_dust(&self, scene: &mut Scene, ground: i32, since_landing: Duration) {
        let frame = frame_at(since_landing, IMPACT_FRAME);
        if frame >= IMPACT_FRAMES {
            return;
        }
        let symbol = ['▒', '░', '░', '.'][frame.min(3) as usize];
        for x in self.columns {
            for spread in 1..=frame as i32 + 1 {
                scene.put(x - spread, ground, symbol, DUST);
                scene.put(x + spread, ground, symbol, DUST);
            }
        }
    }
}

// what a plank is made of
#[derive(Clone, Copy)]
pub struct Wood {
    pub face: Color,
    pub top: Color,
    pub bottom: Color,
}

impl Wood {
    pub const NEW: Self = Self {
        face: WOOD,
        top: WOOD_LIGHT,
        bottom: WOOD_DARK,
    };
}

// a plank a little shorter than the rows it's given, lit from above
pub fn draw_plank(scene: &mut Scene, left: i32, top: i32, width: i32, rows: u16, wood: Wood) {
    let (first, last) = (2 * top + 1, 2 * (top + i32::from(rows)) - 2);
    for y in first..=last {
        let color = match y {
            _ if y == first => wood.top,
            _ if y == last => wood.bottom,
            _ => wood.face,
        };
        for x in left..left + width {
            scene.pixel(x, y, color);
        }
    }
}

// ---- Lettering ----

pub fn lettering_width(text: &str) -> u16 {
    let widths = text.chars().map(|c| small_letter(c)[0].len() as u16 + 1);
    widths.sum::<u16>().saturating_sub(1)
}

// only the letters that signs need; anything else is a gap
fn small_letter(c: char) -> [&'static str; 5] {
    match c {
        'E' => ["###", "#..", "##.", "#..", "###"],
        'I' => ["###", ".#.", ".#.", ".#.", "###"],
        '1' => ["##.", ".#.", ".#.", ".#.", "###"],
        'L' => ["#..", "#..", "#..", "#..", "###"],
        'N' => ["#..#", "##.#", "#.##", "#..#", "#..#"],
        'O' | '0' => ["###", "#.#", "#.#", "#.#", "###"],
        'S' | '5' => ["###", "#..", "###", "..#", "###"],
        'U' => ["#.#", "#.#", "#.#", "#.#", "###"],
        'V' => ["#.#", "#.#", "#.#", "#.#", ".#."],
        'W' => ["#...#", "#...#", "#.#.#", "##.##", "#...#"],
        'Y' => ["#.#", "#.#", ".#.", ".#.", ".#."],
        '2' => ["###", "..#", "###", "#..", "###"],
        '3' => ["###", "..#", ".##", "..#", "###"],
        '4' => ["#.#", "#.#", "###", "..#", "..#"],
        '6' => ["###", "#..", "###", "#.#", "###"],
        '7' => ["###", "..#", "..#", ".#.", ".#."],
        '8' => ["###", "#.#", "###", "#.#", "###"],
        '9' => ["###", "#.#", "###", "..#", "###"],
        _ => ["..", "..", "..", "..", ".."],
    }
}

// the letters of WHACK-A-MOLE, for the title
pub const TITLE: [[&str; 7]; 12] = {
    const W: [&str; 7] = [
        "##...##", "##...##", "##...##", "##.#.##", "#######", "###.###", "##...##",
    ];
    const H: [&str; 7] = [
        "##.##", "##.##", "##.##", "#####", "##.##", "##.##", "##.##",
    ];
    const A: [&str; 7] = [
        ".###.", "##.##", "##.##", "#####", "##.##", "##.##", "##.##",
    ];
    const C: [&str; 7] = [
        ".####", "##...", "##...", "##...", "##...", "##...", ".####",
    ];
    const K: [&str; 7] = [
        "##.##", "##.##", "####.", "###..", "####.", "##.##", "##.##",
    ];
    const DASH: [&str; 7] = ["...", "...", "...", "###", "...", "...", "..."];
    const M: [&str; 7] = [
        "##...##", "###.###", "#######", "##.#.##", "##...##", "##...##", "##...##",
    ];
    // a hole, with room for a mole
    const O: [&str; 7] = [
        ".#####.", "##...##", "##...##", "##...##", "##...##", "##...##", ".#####.",
    ];
    const L: [&str; 7] = [
        "##...", "##...", "##...", "##...", "##...", "##...", "#####",
    ];
    const E: [&str; 7] = [
        "#####", "##...", "##...", "####.", "##...", "##...", "#####",
    ];
    [W, H, A, C, K, DASH, A, DASH, M, O, L, E]
};
pub const TITLE_O: usize = 9; // which of those is the O

// ---- Plants & soil ----

// a flower growing from a row, up to a number of rows tall not counting its head; the breeze bends it
pub fn draw_flower(
    scene: &mut Scene,
    (x, ground): (i32, i32),
    height: u16,
    growth: f32,
    variety: usize,
    bent: bool,
) {
    if growth <= 0.0 {
        return;
    }
    let rows = (f32::from(height) * growth).ceil() as i32;
    for y in ground + 1 - rows..=ground {
        scene.put(x, y, '│', STEM);
    }
    scene.put(x - 1, ground, '\\', STEM);
    scene.put(x + 1, ground, '/', STEM);

    // the head opens once the stem is most of the way up
    let (head_x, head_y) = (x + i32::from(bent), 2 * (ground - rows));
    let petals = PETALS[variety % PETALS.len()];
    if growth > 0.8 {
        scene.picture(head_x - 1, head_y - 1, &[".#.", "#.#", ".#."], petals);
        scene.pixel(head_x, head_y, POLLEN);
    } else {
        scene.pixel(head_x, head_y + 1, petals);
    }
}

// loose soil filling some rows
pub fn draw_soil(scene: &mut Scene, rows: std::ops::Range<u16>) {
    for y in rows.map(i32::from) {
        for x in i32::from(scene.area.x)..i32::from(scene.area.right()) {
            let symbol = [':', ' ', '.', ' '][(x + 2 * y).rem_euclid(4) as usize];
            scene.put(x, y, symbol, DIRT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(2, 2, 40, 12);

    #[test]
    fn pixels_share_a_cell_without_disturbing_each_other_or_the_background() {
        let mut buf = Buffer::empty(AREA);
        let mut scene = Scene::new(&mut buf, AREA);
        scene.clear(3, 3, Color::Blue);

        scene.pixel(3, 7, Color::Red);
        let cell = scene.buf[(3, 3)].clone();
        assert_eq!(
            (cell.symbol(), cell.fg, cell.bg),
            ("▀", Color::Blue, Color::Red)
        );

        scene.pixel(3, 6, Color::Red);
        let cell = scene.buf[(3, 3)].clone();
        assert_eq!((cell.symbol(), cell.bg), (" ", Color::Red));
    }

    #[test]
    fn a_sign_sliding_in_from_any_edge_is_cut_off_cleanly() {
        let sign = Sign {
            heading: "LEVEL 9".into(),
            heading_color: Color::Red,
            lines: ["one".into(), "two".into(), "three".into()],
        };
        assert!(sign.fits(AREA));
        for top in -12..30 {
            let mut buf = Buffer::empty(Rect::new(0, 0, 50, 20));
            let mut scene = Scene::new(&mut buf, AREA);
            let posts = sign.posts(&scene, 0..50, 4);
            sign.draw(&mut scene, top, &posts);

            let outside = |p: &Position| !AREA.contains(*p);
            let blank = Cell::default();
            assert!(
                buf.area
                    .positions()
                    .filter(outside)
                    .all(|p| buf[p] == blank)
            );
        }
    }

    #[test]
    fn every_letter_used_on_a_sign_exists_and_is_even() {
        for c in "LEVEL YOU WIN YOU LOSE 0123456789".chars() {
            let letter = small_letter(c);
            assert!(letter.iter().all(|row| row.len() == letter[0].len()));
            assert_eq!(c == ' ', letter.iter().all(|row| !row.contains('#')), "{c}");
        }
        for letter in TITLE {
            assert!(letter.iter().all(|row| row.len() == letter[0].len()));
        }
    }
}
