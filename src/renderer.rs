// module to handle ratatui message passing for UI layout, content updates, and screen draws

use crate::game_display::GameDisplay;
use crate::message_format::{
    BoardLayout, BoardSnapshot, GamePanelOp, PanelContent, PanelKind, PanelOps, RenderMessage,
    TextPanelOp,
};

use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::execute;

use tokio::sync::{mpsc, watch};
use tokio::time::{self, MissedTickBehavior};

use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Style};
use ratatui::widgets::canvas::Canvas;
use ratatui::{
    Frame,
    widgets::{Block, BorderType, Borders, Paragraph},
};

use std::io::stdout;
use std::time::Duration;

// a little less than 60fps
const RENDER_TICK_DURATION_IN_MILLIS: u64 = 17;

// percentages to define all 3 panels (game, status, board)
const TOP_PANEL_PERC: u16 = 70;
const TOP_LEFT_PANEL_PERC: u16 = 60;

// keyboard controls shown on the bottom line; keep in sync with Game::handle_key_event()
const CONTROLS_BANNER: &str = "Q = Quit | [ = Fewer moles and holes | ] = More moles and holes";

#[derive(Debug)]
// screen layout
struct Screen {
    // ratatui constructs 3 panels across 2 layouts:
    // first, split top & bottom portions (1 layout),
    // then split top left & top right (2nd layout)
    top_panel_percent: u16,
    bottom_panel_percent: u16,
    top_left_panel_percent: u16,
    top_right_panel_percent: u16,
    panels: Vec<Panel>,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            top_panel_percent: TOP_PANEL_PERC,
            bottom_panel_percent: 100 - TOP_PANEL_PERC,
            top_left_panel_percent: TOP_LEFT_PANEL_PERC,
            top_right_panel_percent: 100 - TOP_LEFT_PANEL_PERC,
            panels: vec![
                Panel {
                    panel_kind: PanelKind::Game,
                    title: String::from("Garden"),
                    content: PanelContent::Board(BoardSnapshot::default()),
                    border_color: Color::Green,
                },
                Panel {
                    panel_kind: PanelKind::Status,
                    title: String::from("Journal"),
                    content: PanelContent::Text(String::from("")),
                    border_color: Color::Magenta,
                },
                Panel {
                    panel_kind: PanelKind::Debug,
                    title: String::from("Debug"),
                    content: PanelContent::Text(String::from("")),
                    border_color: Color::Cyan,
                },
            ],
        }
    }
}

impl Screen {
    fn new() -> Self {
        Self::default()
    }

    // accessor for getting a certain panel for editing
    fn panel_mut(&mut self, kind: PanelKind) -> Option<&mut Panel> {
        self.panels.iter_mut().find(|p| p.panel_kind == kind)
    }
}

#[derive(Debug)]
pub struct Panel {
    pub panel_kind: PanelKind,
    pub title: String,
    pub content: PanelContent,
    pub border_color: ratatui::style::Color, // from ratatui::Color
}

#[derive(Debug)]
pub struct Renderer {
    terminal: ratatui::DefaultTerminal, // terminal object with Backend generic
    render_rx: mpsc::Receiver<RenderMessage>,
    trace_rx: mpsc::UnboundedReceiver<RenderMessage>,
    layout_tx: watch::Sender<BoardLayout>, // tells Game where the holes are on screen
    shutdown_rx: watch::Receiver<bool>,
    tick_duration: u64,
    screen: Screen,
}
impl Renderer {
    // display setup - clear screen & set terminal
    pub fn new(
        game_rx: mpsc::Receiver<RenderMessage>,
        deb_rx: mpsc::UnboundedReceiver<RenderMessage>,
        layout_tx: watch::Sender<BoardLayout>,
        quit_rx: watch::Receiver<bool>,
    ) -> Self {
        let terminal = ratatui::init();
        if let Err(e) = execute!(stdout(), EnableMouseCapture) {
            tracing::error!("Couldn't turn on mouse input: {e}");
        }
        Renderer {
            terminal,
            render_rx: game_rx,
            trace_rx: deb_rx,
            layout_tx,
            shutdown_rx: quit_rx,
            tick_duration: RENDER_TICK_DURATION_IN_MILLIS,
            screen: Screen::new(),
        }
    }

    pub async fn run(mut self) -> std::io::Result<()> {
        self.draw()?;
        self.recv_panel_updates().await?;
        Ok(())
    }

    // get updates from Game channel & apply to display
    async fn recv_panel_updates(&mut self) -> std::io::Result<()> {
        let mut interval = time::interval(Duration::from_millis(self.tick_duration));
        // ticks are skipped while there's nothing to draw, so don't try to catch up on them
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut needs_draw = false;

        tracing::info!(
            "Entered Renderer::recv_panel_updates() with tick interval {}ms",
            self.tick_duration
        );

        // wait on messages or shutdown signal, drawing at most once per tick & only after a message
        loop {
            tokio::select! {
                _ = interval.tick(), if needs_draw => {
                    self.draw()?;
                    needs_draw = false;
                }
                _ = self.shutdown_rx.changed() => break,
                Some(msg) = self.render_rx.recv() => {
                    self.apply(msg);
                    needs_draw = true;
                }
                Some(msg) = self.trace_rx.recv() => {
                    self.apply(msg);
                    needs_draw = true;
                }
            }
        }
        Ok(())
    }

    // apply the contents of a message to the screen (but don't draw)
    fn apply(&mut self, msg: RenderMessage) {
        match msg {
            RenderMessage::Resize => {} // drawing always uses the current size
            RenderMessage::Panel(update) => {
                if let Some(panel) = self.screen.panel_mut(update.target) {
                    match update.op {
                        // PanelOps::Game(game_op) => self.update_board(game_op),
                        PanelOps::Game(game_op) => {
                            if let PanelContent::Board(board) = &mut panel.content {
                                match game_op {
                                    GamePanelOp::Replace(snap) => *board = snap,
                                    GamePanelOp::Clear => board.holes.clear(),
                                }
                            }
                        }
                        PanelOps::Text(text_op) => {
                            if let PanelContent::Text(s) = &mut panel.content {
                                match text_op {
                                    TextPanelOp::Append(t) => {
                                        s.push_str(&t);
                                    }
                                    TextPanelOp::Replace(t) => {
                                        s.replace_range(.., &t);
                                    }
                                    TextPanelOp::Clear => {
                                        s.clear();
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // draw the current screen as supplied by render(), telling Game if any holes moved
    pub fn draw(&mut self) -> std::io::Result<()> {
        let mut layout = BoardLayout::default();
        self.terminal
            .draw(|frame| layout = render(frame, &self.screen))?;
        self.layout_tx.send_if_modified(|current| {
            let changed = *current != layout;
            *current = layout;
            changed
        });
        Ok(())
    }
}
// terminal teardown
impl Drop for Renderer {
    fn drop(&mut self) {
        let _ = execute!(stdout(), DisableMouseCapture);
        ratatui::restore();
    }
}

// draw a frame to the screen, returning where the holes were drawn
fn render(frame: &mut Frame, screen: &Screen) -> BoardLayout {
    let mut board_layout = BoardLayout::default();

    // reserve the bottom line for the controls banner
    let [panels_area, banner_area] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(frame.area());
    frame.render_widget(Paragraph::new(CONTROLS_BANNER).centered(), banner_area);

    // slice remaining screen
    let screen_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints(vec![
            Constraint::Percentage(screen.top_panel_percent),
            Constraint::Percentage(screen.bottom_panel_percent),
        ])
        .split(panels_area);

    // split top pane into game areas (Garden & Journal)
    let game_layout = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(vec![
            Constraint::Percentage(screen.top_left_panel_percent),
            Constraint::Percentage(screen.top_right_panel_percent),
        ])
        .split(screen_layout[0]);

    // determine where to draw each panel
    for panel in &screen.panels {
        let area = match panel.panel_kind {
            PanelKind::Game => game_layout[0],
            PanelKind::Status => game_layout[1],
            PanelKind::Debug => screen_layout[1],
        };

        match &panel.content {
            PanelContent::Text(s) => {
                // the Debug panel follows its tail, the others render from the top (for now)
                let scroll_y = match panel.panel_kind {
                    PanelKind::Debug | PanelKind::Status => {
                        let total_lines = s.lines().count() as u16;
                        let inner_height = area.height.saturating_sub(2);
                        total_lines.saturating_sub(inner_height)
                    }
                    PanelKind::Game => 0,
                };

                // create Debug & Status Paragraph widgets
                let widget = Paragraph::new(s.as_str()).scroll((scroll_y, 0)).block(
                    Block::new()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(panel.border_color))
                        .title(panel.title.as_str())
                        .border_type(BorderType::Rounded),
                );
                frame.render_widget(widget, area);
            }
            PanelContent::Board(snapshot) => {
                // draw borders & title
                let mut title = format!(
                    "{} | Score {} | Escaped {}/{}",
                    panel.title, snapshot.score, snapshot.escapes, snapshot.max_escapes
                );
                // shorten it on narrow terminals so the numbers aren't cut off
                if title.len() + 2 > usize::from(area.width) {
                    title = format!(
                        "{} S {} E {}/{}",
                        panel.title, snapshot.score, snapshot.escapes, snapshot.max_escapes
                    );
                }
                let border = Block::new()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(panel.border_color))
                    .title(title)
                    .border_type(BorderType::Rounded);
                let board_area = border.inner(area);
                frame.render_widget(border, area);

                // draw the game board using GameDisplay
                let game_display = GameDisplay::new();
                board_layout = game_display.render(frame, board_area, snapshot);
            }
        }
    }
    board_layout
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message_format::HoleSnapshot;
    use ratatui::{Terminal, backend::TestBackend};

    fn draw_lines(screen: &Screen) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                render(frame, screen);
            })
            .unwrap();
        // the backend wraps each line in quotes
        let text = terminal.backend().to_string();
        text.lines()
            .map(|l| l.trim_matches('"').to_string())
            .collect()
    }

    #[test]
    fn garden_title_fits_the_smallest_supported_screen() {
        let mut screen = Screen::new();
        screen.panel_mut(PanelKind::Game).unwrap().content = PanelContent::Board(BoardSnapshot {
            score: 300,
            escapes: 2,
            max_escapes: 17,
            ..BoardSnapshot::default()
        });
        let title: String = draw_lines(&screen)[0].chars().take(48).collect();
        assert!(title.contains("Garden | Score 300 | Escaped 2/17"));
    }

    #[test]
    fn large_counters_still_fit_between_the_garden_corners() {
        let mut screen = Screen::new();
        screen.panel_mut(PanelKind::Game).unwrap().content = PanelContent::Board(BoardSnapshot {
            score: u32::MAX,
            escapes: u32::MAX,
            max_escapes: u32::MAX,
            ..BoardSnapshot::default()
        });
        let title: String = draw_lines(&screen)[0].chars().take(48).collect();
        assert!(title.contains("Garden"));
        assert_eq!(title.matches(&u32::MAX.to_string()).count(), 3);
        assert!(title.ends_with('╮'));
    }

    #[test]
    fn controls_banner_is_on_the_bottom_line_below_the_panels() {
        let mut terminal = Terminal::new(TestBackend::new(80, 21)).unwrap();

        terminal
            .draw(|frame| {
                render(frame, &Screen::new());
            })
            .unwrap();

        let screen = terminal.backend().to_string();
        let lines: Vec<&str> = screen.lines().collect();
        let (left, right) = lines[20].split_once(CONTROLS_BANNER).unwrap();
        assert!(left.len().abs_diff(right.len()) <= 1, "banner is centered");
        // the other 20 lines keep the 70/30 split
        assert!(lines[0].contains("Garden") && lines[0].contains("Journal"));
        assert!(lines[14].contains("Debug"));
        assert!(lines[19].contains('╰'));
    }

    #[test]
    fn reported_hole_areas_are_screen_positions_inside_the_garden() {
        let mut screen = Screen::new();
        let hole = HoleSnapshot {
            pos_x: 0,
            pos_y: 0,
            mole_height: 0.0,
        };
        screen.panel_mut(PanelKind::Game).unwrap().content = PanelContent::Board(BoardSnapshot {
            holes: vec![hole],
            ..BoardSnapshot::default()
        });
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut layout = BoardLayout::default();

        terminal
            .draw(|frame| layout = render(frame, &screen))
            .unwrap();

        // the middle of the Garden, and its top left border
        assert_eq!(layout.hole_at((24, 8).into()), Some(0));
        assert_eq!(layout.hole_at((0, 0).into()), None);
    }

    #[test]
    fn board_is_drawn_inside_the_garden_border() {
        let mut screen = Screen::new();
        let hole = HoleSnapshot {
            pos_x: 0,
            pos_y: 0,
            mole_height: 1.0,
        };
        let empty = draw_lines(&screen);

        screen.panel_mut(PanelKind::Game).unwrap().content = PanelContent::Board(BoardSnapshot {
            holes: vec![hole],
            ..BoardSnapshot::default()
        });
        let drawn = draw_lines(&screen);

        // the Garden panel is 48x16 on an 80x24 terminal
        assert_ne!(empty, drawn);
        for (y, (before, after)) in empty.iter().zip(&drawn).enumerate() {
            for (x, (b, a)) in before.chars().zip(after.chars()).enumerate() {
                let inside_border = (1..47).contains(&x) && (1..15).contains(&y);
                assert!(inside_border || a == b, "drew outside the panel at {x}/{y}");
            }
        }
    }
}
