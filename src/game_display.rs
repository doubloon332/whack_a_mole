// GameDisplay - Owned by Renderer; takes a BoardSnapshot and draws it as text art

use crate::message_format::{BoardLayout, BoardSnapshot};
use ratatui::{Frame, buffer::Buffer, layout::Rect, style::Color};

const GRASS: Color = Color::Indexed(82);
const DIRT: Color = Color::Indexed(173);
const FUR: Color = Color::Indexed(221);
const FACE: Color = Color::Indexed(213);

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

    fn height(&self) -> u16 {
        self.mole.len() as u16 + u16::from(!self.front.is_empty())
    }

    // a line shows once it's at least half way out, so rising & sinking mirror each other
    fn visible_lines(&self, mole_height: f32) -> usize {
        (mole_height * self.mole.len() as f32).round() as usize
    }

    fn draw(&self, buf: &mut Buffer, x: u16, opening: u16, visible: usize) {
        let ground = |c| match c {
            '/' | '\\' | '‾' => GRASS,
            _ => DIRT,
        };
        for (dy, row) in self.mound.iter().rev().enumerate() {
            draw_row(buf, x, opening - dy as u16, row, ground);
        }
        // Anchor the visible prefix at the opening so the ears appear first.
        for (dy, row) in self.mole.iter().take(visible).rev().enumerate() {
            draw_row(buf, x, opening - dy as u16, row, |c| match c {
                'o' | '^' | 'ω' => FACE,
                _ => FUR,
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
        let mut layout = BoardLayout::default();
        let area = area.intersection(frame.area());
        if area.is_empty() {
            return layout;
        }
        let (columns, rows) = board_size(snapshot);
        let art = HoleArt::for_space(area.width / columns, area.height / rows);
        let buf = frame.buffer_mut();
        let radius = art.width() / 2;
        // Work in half cells for the staggered rows, rounding only at the end.
        let offset = |length: u16, half_cells: u16, count: u16| {
            (u32::from(length) * u32::from(half_cells) / (2 * u32::from(count))) as u16
        };
        for hole in &snapshot.holes {
            let center_x =
                |column| area.x + offset(area.width, 2 * column + 1 + hole.pos_y % 2, columns);
            let x = center_x(hole.pos_x).min(area.right() - 1 - radius);
            let y = area.y + offset(area.height, 2 * hole.pos_y + 1, rows);
            let top = y - art.height() / 2;
            let opening = top + art.mole.len() as u16 - 1;

            // Join the grass to the previous mound without crossing either rim.
            if hole.pos_x > 0 && art.mound.len() > 1 {
                let gap = center_x(hole.pos_x - 1) + radius + 1..x - radius;
                for (i, col) in gap.enumerate() {
                    let blade = if i % 3 == 1 { 'v' } else { '_' };
                    buf[(col, opening)].set_char(blade).set_fg(GRASS);
                }
            }
            art.draw(buf, x, opening, art.visible_lines(hole.mole_height));
            layout
                .holes
                .push(Rect::new(x - radius, top, art.width(), art.height()));
        }
        layout
    }
}

// how many columns & rows of holes the board has, counting an empty board as 1x1
fn board_size(snapshot: &BoardSnapshot) -> (u16, u16) {
    let holes = &snapshot.holes;
    let columns = holes.iter().map(|h| h.pos_x + 1).max().unwrap_or(1);
    let rows = holes.iter().map(|h| h.pos_y + 1).max().unwrap_or(1);
    (columns, rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GameConfig;
    use crate::game::{GAME_TICK_DURATION_IN_MILLIS, MAX_HOLES, MIN_HOLES, init_holes};
    use crate::message_format::HoleSnapshot;
    use crate::mole::{Mole, MoleStage};
    use ratatui::{Terminal, backend::TestBackend};
    use std::time::Duration;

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
            art.draw(&mut empty, x, opening, 0);
            for visible in 1..=art.mole.len() {
                let mut buf = Buffer::empty(area);
                art.draw(&mut buf, x, opening, visible);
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
                let mut mole = Mole {
                    stage: before,
                    ..Mole::new(&GameConfig::default())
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
