// GameDisplay - Owned by Renderer; takes a BoardSnapshot and draws it as text art

use crate::message_format::{BoardSnapshot, HoleSnapshot};

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::text::Text;

// Indexed 256 color for Ratatui (for cross-term compatability; not all support RGB)
const HOLE_COLOR: Color = Color::Indexed(173); // light brown
const MOLE_COLOR: Color = Color::Yellow;

// a hole with & without its mole up; both drawings must be the same size
struct HoleArt {
    empty: &'static str,
    mole_up: &'static str,
}

// largest first - the board uses the first one that fits
const HOLE_ART: [HoleArt; 4] = [
    HoleArt {
        empty: "\n(_______)",
        mole_up: " /‾‾‾‾‾\\ \n( o ^ o )",
    },
    HoleArt {
        empty: "(_______)",
        mole_up: "( o ^ o )",
    },
    HoleArt {
        empty: "(___)",
        mole_up: "(o^o)",
    },
    HoleArt {
        empty: "(_)",
        mole_up: "(M)",
    },
];

// used when nothing else fits
const TINY_HOLE_ART: HoleArt = HoleArt {
    empty: "○",
    mole_up: "●",
};

impl HoleArt {
    // pick the largest art that fits the space each hole has, with a gap between neighbors
    fn for_space(width: u16, height: u16) -> &'static Self {
        HOLE_ART
            .iter()
            .find(|art| {
                let (art_width, art_height) = art.size();
                art_width < width && art_height <= height
            })
            .unwrap_or(&TINY_HOLE_ART)
    }

    fn size(&self) -> (u16, u16) {
        let text = Text::raw(self.empty);
        (text.width() as u16, text.height() as u16)
    }
}

#[derive(Debug)]
pub struct GameDisplay;

impl GameDisplay {
    pub fn new() -> Self {
        Self
    }

    // given a render frame and an area within it, draw the contents of the game snapshot
    pub fn render(&self, frame: &mut Frame, area: Rect, snapshot: &BoardSnapshot) {
        let (columns, rows) = board_size(snapshot);
        let art = HoleArt::for_space(area.width / columns, area.height / rows);

        for hole in &snapshot.holes {
            let drawing = if hole.mole_up {
                Text::styled(art.mole_up, MOLE_COLOR)
            } else {
                Text::styled(art.empty, HOLE_COLOR)
            };
            frame.render_widget(drawing, hole_area(area, columns, rows, hole, art));
        }
    }
}

// how many columns & rows of holes the board has, counting an empty board as 1x1
fn board_size(snapshot: &BoardSnapshot) -> (u16, u16) {
    let holes = &snapshot.holes;
    let columns = holes.iter().map(|h| h.pos_x + 1).max().unwrap_or(1);
    let rows = holes.iter().map(|h| h.pos_y + 1).max().unwrap_or(1);
    (columns, rows)
}

// where to draw a hole: centered in its share of the board, with any extra height above it
fn hole_area(board: Rect, columns: u16, rows: u16, hole: &HoleSnapshot, art: &HoleArt) -> Rect {
    let (width, height) = art.size();
    // measured in half holes, so that odd rows can be shifted by half a hole
    let half_columns = 2 * hole.pos_x + 1 + hole.pos_y % 2;
    let half_rows = 2 * hole.pos_y + 1;
    let center_x = board.x + board.width * half_columns / (2 * columns);
    let center_y = board.y + board.height * half_rows / (2 * rows);

    Rect::new(center_x - width / 2, center_y + 1 - height, width, height).intersection(board)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{MAX_HOLES, MIN_HOLES, init_holes};
    use ratatui::{Terminal, backend::TestBackend};

    // inside of the Garden panel's border on an 80x24 terminal
    const GARDEN: Rect = Rect::new(0, 0, 46, 14);

    fn board(num_holes: u64, mole_up: impl Fn(usize) -> bool) -> BoardSnapshot {
        let holes = init_holes(num_holes)
            .iter()
            .enumerate()
            .map(|(i, h)| HoleSnapshot {
                pos_x: h.pos_x,
                pos_y: h.pos_y,
                mole_up: mole_up(i),
            })
            .collect();
        BoardSnapshot { holes }
    }

    // draw a board filling a panel, returning one string per line
    fn draw(panel: Rect, snapshot: &BoardSnapshot) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(panel.width, panel.height)).unwrap();
        terminal
            .draw(|frame| GameDisplay::new().render(frame, panel, snapshot))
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
        let lines = draw(GARDEN, &board(8, |i| i == 0 || i == 3));

        assert_eq!(
            lines,
            [
                "",
                r"    /‾‾‾‾‾\",
                "   ( o ^ o )       (_______)      (_______)",
                "",
                "",
                "",
                r"            /‾‾‾‾‾\",
                "           ( o ^ o )      (_______)",
                "",
                "",
                "",
                "   (_______)       (_______)      (_______)",
                "",
                "",
            ]
        );
    }

    #[test]
    fn every_hole_is_drawn_whole_at_every_supported_count() {
        for num_holes in MIN_HOLES..=MAX_HOLES {
            let empty = draw(GARDEN, &board(num_holes, |_| false));
            assert_eq!(count(&empty, &[')', '○']), num_holes);
            assert_eq!(count(&empty, &['^', 'M', '●']), 0);

            let raised = draw(GARDEN, &board(num_holes, |_| true));
            assert_eq!(count(&raised, &['^', 'M', '●']), num_holes);
        }
    }

    #[test]
    fn holes_are_still_drawn_when_rows_outnumber_lines() {
        for (width, height) in [(34, 11), (22, 6), (10, 2), (1, 1)] {
            let lines = draw(Rect::new(0, 0, width, height), &board(128, |_| false));

            assert!(count(&lines, &[')', '○']) > 0, "{width}x{height} is blank");
        }
    }

    #[test]
    fn board_without_holes_is_blank() {
        let lines = draw(GARDEN, &board(0, |_| false));

        assert!(lines.iter().all(|line| line.is_empty()));
    }
}
