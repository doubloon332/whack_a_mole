// GameDisplay - Owned by Renderer; takes a BoardSnapshot and returns

use crate::message_format::{BoardSnapshot, HoleSnapshot};

use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Style};
use ratatui::symbols::Marker;
use ratatui::text::Span;
use ratatui::widgets::canvas::{Canvas, Circle, Line};

const VIEWPORT_MIN_X: f64 = -50.0;
const VIEWPORT_MAX_X: f64 = 50.0;
const VIEWPORT_MIN_Y: f64 = -50.0;
const VIEWPORT_MAX_Y: f64 = 50.0;

// Indexed 256 color for Ratatui (for cross-term compatability; not all support RGB)
const HOLE_COLOR: Color = Color::Indexed(130); // brown
const MOLE_COLOR: Color = Color::Indexed(180); // tan

// slightly smaller than the viewport, to leave a gap between neighbors
const HOLE_RADIUS: f64 = 45.0;

const MOLE_FACE: &str = "o.o";
const FACE_WIDTH: u16 = MOLE_FACE.len() as u16;

#[derive(Debug)]
pub struct GameDisplay {
    view_min_x: f64,
    view_max_x: f64,
    view_min_y: f64,
    view_max_y: f64,
}

impl GameDisplay {
    pub fn new() -> Self {
        GameDisplay {
            view_min_x: VIEWPORT_MIN_X,
            view_max_x: VIEWPORT_MAX_X,
            view_min_y: VIEWPORT_MIN_Y,
            view_max_y: VIEWPORT_MAX_Y,
        }
    }

    // given a render frame and an area within it, draw the contents of the game snapshot
    pub fn render(&self, frame: &mut Frame, area: Rect, snapshot: &BoardSnapshot) {
        let (columns, rows) = board_size(snapshot);
        for hole in &snapshot.holes {
            let hole_area = hole_area(area, columns, rows, hole);
            // one line per row of braille dots fills in the mole
            let mole_lines = if hole.mole_up {
                hole_area.height * 4
            } else {
                0
            };

            // each hole gets its own canvas, stretched to fill the hole's area
            let canvas = Canvas::default()
                .x_bounds([self.view_min_x, self.view_max_x])
                .y_bounds([self.view_min_y, self.view_max_y])
                .marker(Marker::Braille)
                .paint(|ctx| {
                    ctx.draw(&Circle::new(0.0, 0.0, HOLE_RADIUS, HOLE_COLOR));
                    for i in 0..mole_lines {
                        let y =
                            HOLE_RADIUS * (2.0 * f64::from(i) / f64::from(mole_lines - 1) - 1.0);
                        let half_width = (HOLE_RADIUS.powi(2) - y.powi(2)).sqrt();
                        ctx.draw(&Line::new(-half_width, y, half_width, y, MOLE_COLOR));
                    }
                });
            frame.render_widget(canvas, hole_area);

            if hole.mole_up {
                let face_area =
                    hole_area.centered(Constraint::Length(FACE_WIDTH), Constraint::Length(1));
                let face = Span::styled(MOLE_FACE, Style::new().fg(Color::Black).bg(MOLE_COLOR));
                frame.render_widget(face, face_area);
            }
        }
    }
}

// how many columns & rows of holes the board has
fn board_size(snapshot: &BoardSnapshot) -> (u16, u16) {
    let holes = &snapshot.holes;
    let columns = holes.iter().map(|h| h.pos_x + 1).max().unwrap_or(0);
    let rows = holes.iter().map(|h| h.pos_y + 1).max().unwrap_or(0);
    (columns, rows)
}

// the part of the board a hole is drawn in; odd rows are shifted by half a hole
fn hole_area(board: Rect, columns: u16, rows: u16, hole: &HoleSnapshot) -> Rect {
    let half_columns = 2 * hole.pos_x + hole.pos_y % 2;
    Rect {
        x: board.x + board.width * half_columns / (2 * columns),
        y: board.y + board.height * hole.pos_y / rows,
        width: board.width / columns,
        height: board.height / rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{MAX_HOLES, MIN_HOLES, init_holes};
    use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};

    // inside of the Garden panel's border on an 80x24 terminal
    const GARDEN: Rect = Rect::new(1, 1, 46, 14);

    fn board(num_holes: u64, mole_up: bool) -> BoardSnapshot {
        let holes = init_holes(num_holes)
            .iter()
            .map(|h| HoleSnapshot {
                pos_x: h.pos_x,
                pos_y: h.pos_y,
                mole_up,
            })
            .collect();
        BoardSnapshot { holes }
    }

    fn draw(snapshot: &BoardSnapshot) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(48, 16)).unwrap();
        terminal
            .draw(|frame| GameDisplay::new().render(frame, GARDEN, snapshot))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn default_board_is_staggered() {
        let areas: Vec<Rect> = board(8, false)
            .holes
            .iter()
            .map(|h| hole_area(GARDEN, 3, 3, h))
            .collect();

        let origins: Vec<_> = areas.iter().map(|a| (a.x, a.y)).collect();
        assert_eq!(
            origins,
            [
                (1, 1),
                (16, 1),
                (31, 1),
                (8, 5),
                (24, 5),
                (1, 10),
                (16, 10),
                (31, 10),
            ]
        );
        assert!(areas.iter().all(|a| (a.width, a.height) == (15, 4)));
    }

    #[test]
    fn every_hole_is_drawn_in_its_own_space_at_every_supported_count() {
        for num_holes in MIN_HOLES..=MAX_HOLES {
            let snapshot = board(num_holes, false);
            let (columns, rows) = board_size(&snapshot);
            let buffer = draw(&snapshot);
            let areas: Vec<Rect> = snapshot
                .holes
                .iter()
                .map(|h| hole_area(GARDEN, columns, rows, h))
                .collect();

            for (i, area) in areas.iter().enumerate() {
                assert_eq!(GARDEN.intersection(*area), *area, "{num_holes} holes");
                assert!(areas[..i].iter().all(|other| !area.intersects(*other)));
                assert!(area.positions().any(|p| buffer[p].symbol() != " "));
            }
        }
    }

    #[test]
    fn every_raised_mole_shows_its_face_at_every_supported_count() {
        for num_holes in MIN_HOLES..=MAX_HOLES {
            let count_faces = |mole_up| {
                let buffer = draw(&board(num_holes, mole_up));
                let text: String = buffer.content().iter().map(|c| c.symbol()).collect();
                text.matches(MOLE_FACE).count() as u64
            };

            assert_eq!(count_faces(false), 0);
            assert_eq!(count_faces(true), num_holes);
        }
    }
}
