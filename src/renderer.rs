// module to handle ratatui message passing for UI layout, content updates, and screen draws

use crate::game_display::GameDisplay;
use crate::message_format::{
    BoardLayout, BoardSnapshot, GamePanelOp, Overlay, PanelContent, PanelKind, PanelOps,
    RenderMessage, TextEntry, TextPanelOp, TextStyle,
};
use crate::overlay_display;

use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::execute;

use tokio::sync::{mpsc, watch};
use tokio::time::{self, MissedTickBehavior};

use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::canvas::Canvas;
use ratatui::{
    Frame,
    widgets::{Block, BorderType, Borders, Paragraph},
};

use std::collections::VecDeque;
use std::io::stdout;
use std::time::Duration;

// a little less than 60fps
const RENDER_TICK_DURATION_IN_MILLIS: u64 = 17;

// percentages to define all 3 panels (game, status, board)
const TOP_PANEL_PERC: u16 = 70;
const TOP_LEFT_PANEL_PERC: u16 = 60;

// keyboard controls shown on the bottom line; keep in sync with Game::handle_key_event()
const CONTROLS_BANNER: &str = "Q = Quit | [ = Fewer moles and holes | ] = More moles and holes";

// how much a text panel remembers, more than the tallest terminal could show
const MAX_TEXT_ENTRIES: usize = 500;

// Journal colors
const LEVEL_COLOR: Color = Color::LightCyan;
const HIT_COLOR: Color = Color::Indexed(208); // orange
const WHACKED_COLOR: Color = Color::LightGreen;
const WON_COLOR: Color = Color::LightMagenta;
const LOST_COLOR: Color = Color::LightRed;
const THOUGHT_COLOR: Color = Color::Yellow;
const THOUGHT_INDENT: &str = "  ";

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
    overlay: Option<Overlay>,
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
                    content: PanelContent::Text(VecDeque::new()),
                    border_color: Color::Magenta,
                },
                Panel {
                    panel_kind: PanelKind::Debug,
                    title: String::from("Debug"),
                    content: PanelContent::Text(VecDeque::new()),
                    border_color: Color::Cyan,
                },
            ],
            overlay: None,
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
            RenderMessage::Overlay(overlay) => self.screen.overlay = overlay,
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
                            if let PanelContent::Text(entries) = &mut panel.content {
                                update_text(entries, text_op);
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
            PanelContent::Text(entries) => {
                // draw borders & title
                let border = Block::new()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(panel.border_color))
                    .title(panel.title.as_str())
                    .border_type(BorderType::Rounded);
                let text_area = border.inner(area);
                let lines = newest_lines(entries, text_area.width, text_area.height);
                frame.render_widget(Paragraph::new(lines).block(border), area);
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
    if let Some(overlay) = &screen.overlay {
        board_layout.choices = overlay_display::render(frame, game_layout[0], overlay);
    }
    board_layout
}

// apply an operation to a text panel's contents
fn update_text(entries: &mut VecDeque<TextEntry>, op: TextPanelOp) {
    match op {
        TextPanelOp::Append(entry) => {
            entries.push_back(entry);
            if entries.len() > MAX_TEXT_ENTRIES {
                entries.pop_front();
            }
        }
        TextPanelOp::Replace(entry) => *entries = VecDeque::from([entry]),
        TextPanelOp::Clear => entries.clear(),
    }
}

// the end of a text panel's contents, wrapped to its width: as many lines as fit its height
fn newest_lines(entries: &VecDeque<TextEntry>, width: u16, height: u16) -> Vec<Line<'static>> {
    let height = usize::from(height);
    // work backwards, so that only entries that will be seen are wrapped
    let mut lines = vec![];
    for entry in entries.iter().rev() {
        if lines.len() >= height {
            break;
        }
        lines.extend(entry_lines(entry, usize::from(width)).into_iter().rev());
    }
    lines.truncate(height);
    lines.reverse();
    lines
}

// one entry, styled & wrapped with every line indented alike
fn entry_lines(entry: &TextEntry, width: usize) -> Vec<Line<'static>> {
    let (indent, style) = match entry.style {
        TextStyle::Plain => ("", Style::default()),
        TextStyle::Level => ("", Style::default().fg(LEVEL_COLOR).bold()),
        TextStyle::Hit => ("", Style::default().fg(HIT_COLOR)),
        TextStyle::Whacked => ("", Style::default().fg(WHACKED_COLOR)),
        TextStyle::Won => ("", Style::default().fg(WON_COLOR).bold()),
        TextStyle::Lost => ("", Style::default().fg(LOST_COLOR).bold()),
        TextStyle::Thought => (THOUGHT_INDENT, Style::default().fg(THOUGHT_COLOR).italic()),
    };
    wrap(&entry.text, width.saturating_sub(indent.len()))
        .into_iter()
        .map(|line| Line::styled(format!("{indent}{line}"), style))
        .collect()
}

// split text into lines at word boundaries (ratatui's own wrapping can't keep an indent)
fn wrap(text: &str, width: usize) -> Vec<String> {
    let text_width = |s: &str| Span::raw(s).width();
    let mut lines = vec![];
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if !line.is_empty() {
                if text_width(&line) + 1 + text_width(word) <= width {
                    line.push(' ');
                } else {
                    lines.push(std::mem::take(&mut line));
                }
            }
            if text_width(word) <= width {
                line.push_str(word);
                continue;
            }
            // too long for any line, so break it wherever it runs out of room
            for c in word.chars() {
                line.push(c);
                if text_width(&line) > width && line.chars().count() > 1 {
                    line.pop();
                    lines.push(std::mem::replace(&mut line, String::from(c)));
                }
            }
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message_format::HoleSnapshot;
    use ratatui::{Terminal, backend::TestBackend, layout::Rect, style::Modifier};
    use std::collections::HashSet;

    fn draw_lines(screen: &Screen) -> Vec<String> {
        draw_lines_at(screen, 80, 24)
    }

    fn draw_lines_at(screen: &Screen, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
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
            mole_height: 0.0,
            ..HoleSnapshot::default()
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
        assert_eq!(layout.garden, Rect::new(1, 1, 46, 14));
    }

    #[test]
    fn board_is_drawn_inside_the_garden_border() {
        let mut screen = Screen::new();
        let hole = HoleSnapshot {
            mole_height: 1.0,
            ..HoleSnapshot::default()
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

    fn screen_with(kind: PanelKind, entries: impl IntoIterator<Item = TextEntry>) -> Screen {
        let mut screen = Screen::new();
        screen.panel_mut(kind).unwrap().content = PanelContent::Text(entries.into_iter().collect());
        screen
    }

    // what's written in the Journal on an 80x24 terminal, without the blank lines
    fn journal_lines(screen: &Screen) -> Vec<String> {
        draw_lines(screen)[1..15]
            .iter()
            .map(|line| line.chars().skip(49).take(30).collect::<String>())
            .map(|line| line.trim_end().to_string())
            .filter(|line| !line.is_empty())
            .collect()
    }

    #[test]
    fn long_journal_entries_wrap_at_words_and_thoughts_stay_indented() {
        let screen = screen_with(
            PanelKind::Status,
            [
                TextEntry::plain("Bartholomew hit for 50 damage, and then some!"),
                TextEntry::thought("Two of the gateposts have asked to be seen separately."),
            ],
        );

        // the Journal is 30 columns wide inside its border
        assert_eq!(
            journal_lines(&screen),
            [
                "Bartholomew hit for 50 damage,",
                "and then some!",
                "  Two of the gateposts have",
                "  asked to be seen separately.",
            ]
        );
    }

    #[test]
    fn a_word_too_long_for_a_line_is_broken_rather_than_cut_off() {
        let screen = screen_with(
            PanelKind::Status,
            [TextEntry::thought(format!("Oh {}", "a".repeat(40)))],
        );

        assert_eq!(
            journal_lines(&screen),
            [
                String::from("  Oh"),
                format!("  {}", "a".repeat(28)),
                format!("  {}", "a".repeat(12)),
            ]
        );
    }

    #[test]
    fn thoughts_look_different_from_event_lines() {
        let screen = screen_with(
            PanelKind::Status,
            [TextEntry::plain("Event"), TextEntry::thought("Thought")],
        );
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                render(frame, &screen);
            })
            .unwrap();

        let buffer = terminal.backend().buffer();
        let (event, thought) = (&buffer[(49, 1)], &buffer[(51, 2)]);
        assert_eq!((event.symbol(), thought.symbol()), ("E", "T"));
        assert_ne!(event.fg, thought.fg);
        assert!(thought.modifier.contains(Modifier::ITALIC));
        assert!(!event.modifier.contains(Modifier::ITALIC));
    }

    #[test]
    fn every_kind_of_writing_has_its_own_color() {
        let styles = [
            TextStyle::Plain,
            TextStyle::Level,
            TextStyle::Hit,
            TextStyle::Whacked,
            TextStyle::Won,
            TextStyle::Lost,
            TextStyle::Thought,
        ];

        let colors: HashSet<_> = styles
            .iter()
            .map(|&style| entry_lines(&TextEntry::new(style, "Oh"), 30)[0].style.fg)
            .collect();

        assert_eq!(colors.len(), styles.len());
    }

    #[test]
    fn text_panels_show_the_newest_entry_at_any_size() {
        for kind in [PanelKind::Status, PanelKind::Debug] {
            let entries = (0..100).map(|i| TextEntry::thought(format!("entry {i} is a wide one")));
            let screen = screen_with(kind, entries);

            // as if the terminal were being resized
            for (width, height) in [(80, 24), (50, 12), (200, 60), (80, 24)] {
                let text = draw_lines_at(&screen, width, height).concat();
                assert!(text.contains("entry 99"), "{kind:?} at {width}x{height}");
                assert!(!text.contains("entry 0 "), "{kind:?} at {width}x{height}");
            }
        }
    }

    #[test]
    fn the_newest_text_ends_on_the_last_line_of_a_full_journal() {
        let entries = (0..100)
            .map(|i| TextEntry::plain(format!("entry {i} is long enough to need wrapping")));
        let screen = screen_with(PanelKind::Status, entries);

        let lines = journal_lines(&screen);

        assert_eq!(lines.len(), 14);
        assert_eq!(lines[12..], ["entry 99 is long enough to", "need wrapping"]);
    }

    #[test]
    fn tiny_terminals_do_not_crash_the_text_panels() {
        let screen = screen_with(PanelKind::Status, [TextEntry::thought("Oh dear")]);

        for width in 1..12 {
            for height in 1..12 {
                draw_lines_at(&screen, width, height);
            }
        }
    }

    #[test]
    fn old_entries_are_dropped_once_a_panel_is_full() {
        let mut entries = VecDeque::new();

        for i in 0..MAX_TEXT_ENTRIES + 10 {
            let entry = TextEntry::plain(i.to_string());
            update_text(&mut entries, TextPanelOp::Append(entry));
        }

        assert_eq!(entries.len(), MAX_TEXT_ENTRIES);
        assert_eq!(entries[0].text, "10");
    }
}
