// module to handle ratatui message passing for UI layout, content updates, and screen draws

use crate::game_display::GameDisplay;
use crate::message_format::{
    BoardLayout, BoardSnapshot, CardSnapshot, GamePanelOp, Overlay, PanelContent, PanelKind,
    PanelOps, RenderMessage, TextEntry, TextPanelOp, TextStyle, TraceTag, is_same_card,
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
    Frame, Terminal,
    backend::Backend,
    widgets::{Block, BorderType, Borders, Paragraph},
};

use std::collections::VecDeque;
use std::io::stdout;
use std::time::{Duration, Instant};

// a little less than 60fps
const RENDER_TICK_DURATION_IN_MILLIS: u64 = 17;

// percentages to define all 3 panels (game, status, board)
const TOP_PANEL_PERC: u16 = 70;
const TOP_LEFT_PANEL_PERC: u16 = 60;

// controls shown on the bottom line; keep in sync with Game::handle_key_event()
const PLAYING_CONTROLS: &str = "Q = Quit";
const START_CONTROLS: &str = "Arrows or 1-3 = Choose | Enter or click = Start | Q = Quit";
const CLEARED_CONTROLS: &str = "Enter = Next level | Q = Quit";
const GAME_OVER_CONTROLS: &str = "Enter = Back to the start | Q = Quit";

// how much a text panel remembers, more than the tallest terminal could show
const MAX_TEXT_ENTRIES: usize = 500;

// Journal colors
const LEVEL_COLOR: Color = Color::LightCyan;
const HIT_COLOR: Color = Color::Indexed(208); // orange
const WHACKED_COLOR: Color = Color::LightGreen;
const ESCAPED_COLOR: Color = Color::Indexed(196); // red, but not the same one as losing
const WON_COLOR: Color = Color::LightMagenta;
const LOST_COLOR: Color = Color::LightRed;
const THOUGHT_COLOR: Color = Color::Yellow;
const THOUGHT_INDENT: &str = "  ";

// Debug panel; the tasks' colors are with the rest of its settings, in tracing_layer.rs
const TRACE_TIME_COLOR: Color = Color::DarkGray;
const TASK_WIDTH: usize = 8; // of the longest name, to line up what they say
const MIN_TRACE_WIDTH: usize = 12; // with less than this for the words, drop the time, then the task

// how often to say how drawing is going
const HEALTH_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug)]
// screen layout
pub struct Screen {
    // ratatui constructs 3 panels across 2 layouts:
    // first, split top & bottom portions (1 layout),
    // then split top left & top right (2nd layout)
    top_panel_percent: u16,
    bottom_panel_percent: u16,
    top_left_panel_percent: u16,
    top_right_panel_percent: u16,
    panels: Vec<Panel>,
    overlay: Option<Overlay>,
    card: CardSnapshot, // how the overlay looks, if there is one
    has_game: bool,     // whether the Game has said what's on yet
    has_changed: bool,  // since it was last drawn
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
            card: CardSnapshot::default(),
            has_game: false,
            has_changed: false,
        }
    }
}

impl Screen {
    pub fn new() -> Self {
        Self::default()
    }

    // accessor for getting a certain panel for editing
    fn panel_mut(&mut self, kind: PanelKind) -> Option<&mut Panel> {
        self.panels.iter_mut().find(|p| p.panel_kind == kind)
    }

    fn set_overlay(&mut self, overlay: Option<Overlay>) {
        // the last card's animation is over, but choosing a difficulty doesn't restart the start card's
        if !is_same_card(overlay, self.overlay) {
            self.card = CardSnapshot::default();
        }
        self.overlay = overlay;
    }

    // apply the contents of a message (but don't draw)
    pub fn apply(&mut self, msg: RenderMessage) {
        self.has_changed = true;
        match msg {
            RenderMessage::Tick(messages) => {
                self.has_game = true;
                for message in messages {
                    self.apply(message);
                }
            }
            RenderMessage::Resize => {} // drawing always uses the current size
            RenderMessage::Overlay(overlay) => self.set_overlay(overlay),
            RenderMessage::Card(card) => self.card = card,
            RenderMessage::Panel(update) => {
                if let Some(panel) = self.panel_mut(update.target) {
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

    // before the Game's first tick there's only an empty garden, which nobody should see
    pub fn needs_draw(&self) -> bool {
        self.has_game && self.has_changed
    }

    // draw on any terminal, real or not, returning where everything went
    pub fn draw<B: Backend>(
        &mut self,
        terminal: &mut Terminal<B>,
    ) -> Result<BoardLayout, B::Error> {
        let mut layout = BoardLayout::default();
        terminal.draw(|frame| layout = render(frame, self))?;
        self.has_changed = false;
        Ok(layout)
    }

    pub fn overlay(&self) -> Option<Overlay> {
        self.overlay
    }

    pub fn board(&self) -> Option<&BoardSnapshot> {
        self.panels.iter().find_map(|panel| match &panel.content {
            PanelContent::Board(board) => Some(board),
            PanelContent::Text(_) => None,
        })
    }

    // the controls that work right now
    fn controls(&self) -> &'static str {
        match self.overlay {
            None => PLAYING_CONTROLS,
            Some(Overlay::Start { .. }) => START_CONTROLS,
            Some(Overlay::LevelCleared { .. }) => CLEARED_CONTROLS,
            Some(Overlay::Won { .. } | Overlay::Lost { .. }) => GAME_OVER_CONTROLS,
        }
    }
}

#[derive(Debug)]
pub struct Panel {
    pub panel_kind: PanelKind,
    pub title: String,
    pub content: PanelContent,
    pub border_color: ratatui::style::Color, // from ratatui::Color
}

// how it's gone since the last report, for the Debug panel
#[derive(Debug)]
pub struct Health {
    since: Instant,
    draws: u32,
    slowest: Duration,
    messages: u32,        // from Game & Journal
    longest_queue: usize, // of those, at most
    has_news: bool,
}

impl Health {
    pub fn new(now: Instant) -> Self {
        Self {
            since: now,
            draws: 0,
            slowest: Duration::ZERO,
            messages: 0,
            longest_queue: 0,
            has_news: false,
        }
    }

    // A message was just taken off the queue, which is the only way it gets shorter, so counting then
    // can't miss it at its longest. It may count one too many, if another has already taken its place.
    pub fn received(&mut self, message: &RenderMessage, queue: &mpsc::Receiver<RenderMessage>) {
        self.messages += 1;
        let was_waiting = (queue.len() + 1).min(queue.max_capacity());
        self.longest_queue = self.longest_queue.max(was_waiting);
        self.has_news |= !is_only_a_card_moving(message);
    }

    pub fn drew(&mut self, took: Duration) {
        self.draws += 1;
        self.slowest = self.slowest.max(took);
    }

    // Sum up & start again. This line has to be drawn too, so say nothing if there's no other news, or
    // a game that's waiting for its player would keep itself busy and push its last lines out of view.
    pub fn report(&mut self, now: Instant, queue: &mpsc::Receiver<RenderMessage>) {
        let past = std::mem::replace(self, Self::new(now));
        if past.has_news {
            tracing::info!(
                last_s = (now - past.since).as_secs_f64(), // more than one if something held it up
                draws = past.draws,
                slowest_ms = past.slowest.as_secs_f64() * 1000.0,
                messages = past.messages,
                longest_queue = past.longest_queue.max(queue.len()),
            );
        }
    }
}

// cards never quite stop moving while they wait for the player
fn is_only_a_card_moving(message: &RenderMessage) -> bool {
    match message {
        RenderMessage::Tick(messages) => messages
            .iter()
            .all(|message| matches!(message, RenderMessage::Card(_))),
        _ => false,
    }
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
    health: Health,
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
            health: Health::new(Instant::now()),
        }
    }

    pub async fn run(mut self) -> std::io::Result<()> {
        self.recv_panel_updates().await?;
        Ok(())
    }

    // get updates from Game channel & apply to display
    async fn recv_panel_updates(&mut self) -> std::io::Result<()> {
        let mut interval = time::interval(Duration::from_millis(self.tick_duration));
        // ticks are skipped while there's nothing to draw, so don't try to catch up on them
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        // an ordinary interval would start with a tick right away, before there's anything to report
        let mut health_interval =
            time::interval_at(time::Instant::now() + HEALTH_INTERVAL, HEALTH_INTERVAL);
        health_interval.set_missed_tick_behavior(MissedTickBehavior::Delay);

        tracing::debug!(
            "Entered Renderer::recv_panel_updates() with tick interval {}ms",
            self.tick_duration
        );

        // wait on messages or shutdown signal, drawing at most once per tick & only after a message
        loop {
            tokio::select! {
                _ = interval.tick(), if self.screen.needs_draw() => self.draw()?,
                _ = self.shutdown_rx.changed() => break,
                _ = health_interval.tick() => self.health.report(Instant::now(), &self.render_rx),
                Some(msg) = self.render_rx.recv() => {
                    self.health.received(&msg, &self.render_rx);
                    self.screen.apply(msg);
                }
                Some(msg) = self.trace_rx.recv() => self.screen.apply(msg),
            }
        }
        Ok(())
    }

    // draw the current screen as supplied by render(), telling Game if any holes moved
    pub fn draw(&mut self) -> std::io::Result<()> {
        let started_at = Instant::now();
        let layout = self.screen.draw(&mut self.terminal)?;
        self.health.drew(started_at.elapsed());
        send_layout(&self.layout_tx, layout);
        Ok(())
    }
}

// tell Game where everything is now, if anything moved
pub fn send_layout(layout_tx: &watch::Sender<BoardLayout>, layout: BoardLayout) {
    let holes = layout.holes.len();
    let overlay = layout.overlay;
    let mut is_new_view = false;
    layout_tx.send_if_modified(|current| {
        let changed = *current != layout;
        is_new_view = !is_same_card(current.overlay, overlay) || current.holes != layout.holes;
        *current = layout;
        changed
    });
    // saucepans move all the time, which isn't worth a line
    if is_new_view {
        let view = if overlay.is_some() { "card" } else { "garden" };
        tracing::info!(holes, "New {view} drawn, layout sent to Game");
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
    frame.render_widget(Paragraph::new(screen.controls()).centered(), banner_area);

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
                let title = garden_title(&panel.title, snapshot, area.width);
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
    board_layout.overlay = screen.overlay;
    if let Some(overlay) = &screen.overlay {
        board_layout.choices = overlay_display::draw(
            frame.buffer_mut(),
            panels_area,
            board_layout.garden,
            overlay,
            &screen.card,
        );
    }
    board_layout
}

// how the level is going, spelled out as far as fits between the corners of a panel
fn garden_title(name: &str, snapshot: &BoardSnapshot, panel_width: u16) -> String {
    let BoardSnapshot {
        level,
        whacks,
        whacks_to_clear,
        score,
        escapes,
        max_escapes,
        ..
    } = snapshot;
    let full = format!(
        "{name} | Level {level} | Whacked {whacks}/{whacks_to_clear} | Score {score} | \
        Escaped {escapes}/{max_escapes}"
    );
    let short = format!(
        "Level {level}: {whacks}/{whacks_to_clear} | Score {score} | Escaped {escapes}/{max_escapes}"
    );
    let shortest =
        format!("L{level} {whacks}/{whacks_to_clear} S {score} E {escapes}/{max_escapes}");
    [full, short]
        .into_iter()
        .find(|title| title.len() + 2 <= usize::from(panel_width))
        .unwrap_or(shortest)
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
        TextPanelOp::ReplaceLast(entry) => {
            entries.pop_back();
            entries.push_back(entry);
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

// A trace, after its time & task, with any line that has to wrap kept clear of them. A narrow panel
// drops the time, and then the task, to leave room for what happened.
fn trace_lines(tag: &TraceTag, text: &str, width: usize) -> Vec<Line<'static>> {
    let time = format!("{} ", tag.time);
    let task = format!("{:TASK_WIDTH$} ", tag.task);
    let mut start = vec![
        Span::styled(time, Style::default().fg(TRACE_TIME_COLOR)),
        Span::styled(task, Style::default().fg(tag.color).bold()),
    ];
    let mut indent: usize = start.iter().map(Span::width).sum();
    while !start.is_empty() && width < indent + MIN_TRACE_WIDTH {
        indent -= start.remove(0).width();
    }
    wrap(text, width - indent)
        .into_iter()
        .map(|line| {
            let mut spans = std::mem::replace(&mut start, vec![Span::raw(" ".repeat(indent))]);
            spans.push(Span::raw(line));
            Line::from(spans)
        })
        .collect()
}

// one entry, styled & wrapped with every line indented alike
fn entry_lines(entry: &TextEntry, width: usize) -> Vec<Line<'static>> {
    if let Some(tag) = &entry.tag {
        return trace_lines(tag, &entry.text, width);
    }
    let (indent, style) = match entry.style {
        TextStyle::Plain => ("", Style::default()),
        TextStyle::Level => ("", Style::default().fg(LEVEL_COLOR).bold()),
        TextStyle::Hit => ("", Style::default().fg(HIT_COLOR)),
        TextStyle::Whacked => ("", Style::default().fg(WHACKED_COLOR)),
        TextStyle::Escaped => ("", Style::default().fg(ESCAPED_COLOR)),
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
    use crate::config::Difficulty;
    use crate::message_format::{HoleSnapshot, PanelUpdate};
    use crate::tracing_layer::testing::Listener;
    use ratatui::{backend::TestBackend, layout::Rect, style::Modifier};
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

    // the top line of the Garden, with its corners
    fn garden_title_at(width: u16, snapshot: BoardSnapshot) -> String {
        let mut screen = Screen::new();
        screen.panel_mut(PanelKind::Game).unwrap().content = PanelContent::Board(snapshot);
        let line = &draw_lines_at(&screen, width, 24)[0];
        line.chars().take_while(|c| *c != '╮').collect()
    }

    fn late_in_a_level() -> BoardSnapshot {
        BoardSnapshot {
            level: 3,
            whacks: 12,
            whacks_to_clear: 20,
            score: 12300,
            escapes: 12,
            max_escapes: 50,
            ..BoardSnapshot::default()
        }
    }

    #[test]
    fn garden_title_fits_the_smallest_supported_screen() {
        assert!(
            garden_title_at(80, late_in_a_level())
                .contains("Level 3: 12/20 | Score 12300 | Escaped 12/50")
        );
    }

    #[test]
    fn garden_title_spells_everything_out_when_there_is_room() {
        assert!(
            garden_title_at(120, late_in_a_level())
                .contains("Garden | Level 3 | Whacked 12/20 | Score 12300 | Escaped 12/50")
        );
    }

    #[test]
    fn huge_counters_still_fit_between_the_garden_corners() {
        let title = garden_title_at(
            80,
            BoardSnapshot {
                score: u32::MAX,
                escapes: 9999,
                max_escapes: 9999,
                ..late_in_a_level()
            },
        );
        assert!(title.contains("L3 12/20 S 4294967295 E 9999/9999"));
    }

    #[test]
    fn the_controls_suit_what_is_on_screen() {
        for (overlay, expected) in [
            (None, PLAYING_CONTROLS),
            (
                Some(Overlay::Start {
                    selected: Difficulty::Easy,
                }),
                START_CONTROLS,
            ),
            (Some(Overlay::LevelCleared { level: 1 }), CLEARED_CONTROLS),
            (Some(Overlay::Won { score: 1 }), GAME_OVER_CONTROLS),
            (
                Some(Overlay::Lost { level: 1, score: 1 }),
                GAME_OVER_CONTROLS,
            ),
        ] {
            let mut screen = Screen::new();
            screen.set_overlay(overlay);

            let controls = &draw_lines(&screen)[23];
            assert!(controls.contains(expected), "{overlay:?}");
            // the number of moles is up to the difficulty
            assert!(!controls.contains(['[', ']']), "{controls}");
        }
    }

    #[test]
    fn the_start_controls_fit_a_narrow_terminal() {
        assert!(START_CONTROLS.len() <= 60);
    }

    #[test]
    fn nothing_is_drawn_until_the_game_says_what_is_on() {
        let mut screen = Screen::new();
        assert!(!screen.needs_draw());
        // tracing starts before the game does
        screen.apply(RenderMessage::Panel(PanelUpdate {
            target: PanelKind::Debug,
            op: PanelOps::Text(TextPanelOp::Append(TextEntry::plain("Started"))),
        }));
        assert!(!screen.needs_draw());

        screen.apply(RenderMessage::Tick(vec![
            RenderMessage::Overlay(Some(Overlay::Start {
                selected: Difficulty::Medium,
            })),
            RenderMessage::Panel(PanelUpdate {
                target: PanelKind::Game,
                op: PanelOps::Game(GamePanelOp::Replace(late_in_a_level())),
            }),
        ]));

        assert!(screen.needs_draw());
        assert!(draw_lines(&screen)[23].contains(START_CONTROLS));
    }

    #[test]
    fn the_layout_says_which_card_was_up() {
        for overlay in [
            None,
            Some(Overlay::Start {
                selected: Difficulty::Hard,
            }),
            Some(Overlay::Won { score: 1 }),
        ] {
            let mut screen = Screen::new();
            screen.set_overlay(overlay);
            let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
            let mut layout = BoardLayout::default();
            terminal
                .draw(|frame| layout = render(frame, &screen))
                .unwrap();

            assert_eq!(layout.overlay, overlay);
        }
    }

    #[test]
    fn a_new_card_starts_from_the_beginning_but_a_new_choice_does_not() {
        let start = |selected| Some(Overlay::Start { selected });
        let arrived = CardSnapshot {
            age: Duration::from_secs(1),
            ..CardSnapshot::default()
        };
        let mut screen = Screen::new();
        screen.set_overlay(start(Difficulty::Easy));
        screen.card = arrived;

        screen.set_overlay(start(Difficulty::Hard));
        assert_eq!(screen.card, arrived);

        for overlay in [
            Some(Overlay::Won { score: 1 }),
            None,
            start(Difficulty::Hard),
        ] {
            screen.card = arrived;
            screen.set_overlay(overlay);
            assert_eq!(screen.card, CardSnapshot::default(), "{overlay:?}");
        }
    }

    #[test]
    fn the_journal_stays_readable_behind_a_card() {
        for overlay in [
            Overlay::LevelCleared { level: 1 },
            Overlay::Won { score: 1 },
            Overlay::Lost { level: 1, score: 1 },
        ] {
            let mut screen = screen_with(PanelKind::Status, [TextEntry::thought("Oh dear")]);
            let before = draw_lines(&screen);
            screen.set_overlay(Some(overlay));

            let after = draw_lines(&screen);

            assert_ne!(before, after);
            for (before, after) in before.iter().zip(&after).take(23) {
                let right_of_garden = |line: &str| line.chars().skip(47).collect::<String>();
                assert_eq!(right_of_garden(before), right_of_garden(after));
            }
        }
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
        let (left, right) = lines[20].split_once(PLAYING_CONTROLS).unwrap();
        assert!(left.len().abs_diff(right.len()) <= 1, "banner is centered");
        // the other 20 lines keep the 70/30 split
        assert!(lines[0].contains("Level") && lines[0].contains("Journal"));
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
            TextStyle::Escaped,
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
    fn the_health_line_sums_up_the_time_since_the_last_one() {
        let millis = Duration::from_millis;
        let board = || RenderMessage::Tick(vec![RenderMessage::Overlay(None)]);
        let (tx, mut queue) = mpsc::channel(5);
        let now = Instant::now();
        let mut listener = Listener::new();
        let mut health = Health::new(now);
        for _ in 0..3 {
            tx.try_send(board()).unwrap();
        }
        while let Ok(message) = queue.try_recv() {
            health.received(&message, &queue);
        }
        health.drew(millis(3));
        health.drew(millis(1));
        let now = now + millis(1000);
        health.report(now, &queue);
        assert_eq!(
            listener.lines(),
            ["RENDERER Last 1.0s: 2 draws, slowest 3.0ms, 3 messages, queue ≤ 3"]
        );

        // the next one starts from nothing, and says so if something held it up
        health.received(&board(), &queue);
        health.drew(millis(1));
        let now = now + millis(3400);
        health.report(now, &queue);
        assert_eq!(
            listener.lines(),
            ["RENDERER Last 3.4s: 1 draw, slowest 1.0ms, 1 message, queue ≤ 1"]
        );

        // drawing that line isn't news, and nor is a card that's only passing the time
        let card = RenderMessage::Card(CardSnapshot::default());
        health.received(&RenderMessage::Tick(vec![card]), &queue);
        health.drew(millis(1));
        health.report(now + millis(1000), &queue);
        assert_eq!(listener.lines(), [""; 0]);
    }

    #[test]
    fn the_queue_was_never_longer_than_the_health_line_says() {
        let (tx, mut queue) = mpsc::channel(2);
        let send = || tx.try_send(RenderMessage::Resize).unwrap();
        let now = Instant::now();
        let mut listener = Listener::new();
        let mut health = Health::new(now);
        let mut said = |health: &mut Health, queue: &mpsc::Receiver<RenderMessage>| {
            health.report(now, queue);
            let line = listener.lines().remove(0);
            line.rsplit(", ").next().unwrap().to_string()
        };

        // a slot can be filled again before the queue is counted, but there are only two
        send();
        send();
        let message = queue.try_recv().unwrap();
        send();
        health.received(&message, &queue);
        assert_eq!(said(&mut health, &queue), "queue ≤ 2");

        // some may have arrived since the last message was taken
        while queue.try_recv().is_ok() {}
        health.received(&message, &queue);
        send();
        send();
        assert_eq!(said(&mut health, &queue), "queue ≤ 2");
    }

    #[test]
    fn only_a_new_view_is_worth_a_line_but_every_change_of_layout_is_sent() {
        let (layout_tx, mut layout_rx) = watch::channel(BoardLayout::default());
        let garden = BoardLayout {
            holes: vec![Rect::new(0, 0, 5, 3)],
            ..BoardLayout::default()
        };
        let saucepan = BoardLayout {
            saucepans: vec![(0, Rect::new(0, 0, 5, 1))],
            ..garden.clone()
        };
        let card = BoardLayout {
            overlay: Some(Overlay::Won { score: 1 }),
            ..garden.clone()
        };
        let mut listener = Listener::new();

        for (layout, is_sent, expected) in [
            (&garden, true, Some("New garden drawn")),
            (&garden, false, None),
            (&saucepan, true, None),
            (&card, true, Some("New card drawn")),
        ] {
            send_layout(&layout_tx, layout.clone());

            assert_eq!(layout_rx.has_changed().unwrap(), is_sent);
            assert_eq!(*layout_rx.borrow_and_update(), *layout);
            let expected = expected.map(|e| format!("RENDERER {e}, layout sent to Game, 1 hole"));
            assert_eq!(listener.lines(), Vec::from_iter(expected));
        }
    }

    #[test]
    fn a_trace_that_has_to_wrap_stays_clear_of_the_times_and_names() {
        let tag = TraceTag {
            time: "31.482".into(),
            task: "GAME",
            color: Color::Green,
        };
        let entry = TextEntry::trace(tag, "Click 2,2 → no hole there");
        let lines: Vec<String> = entry_lines(&entry, 30)
            .iter()
            .map(Line::to_string)
            .collect();

        assert_eq!(
            lines,
            [
                "31.482 GAME     Click 2,2 → no",
                "                hole there",
            ]
        );
    }

    #[test]
    fn a_narrow_panel_gives_up_the_time_and_then_the_name_to_keep_a_trace_readable() {
        let tag = TraceTag {
            time: "31.482".into(),
            task: "GAME",
            color: Color::Green,
        };
        let entry = TextEntry::trace(tag, "Click 2,2 → no hole there");
        for (width, expected) in [
            (24, ["GAME     Click 2,2 → no", "         hole there"]),
            (18, ["Click 2,2 → no", "hole there"]),
        ] {
            let lines: Vec<String> = entry_lines(&entry, width)
                .iter()
                .map(Line::to_string)
                .collect();

            assert_eq!(lines, expected, "{width} columns");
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

    #[test]
    fn only_the_newest_entry_is_rewritten() {
        let mut entries = VecDeque::from(["Level 1", "Pip hit"].map(TextEntry::plain));

        let entry = TextEntry::plain("Pip hit again");
        update_text(&mut entries, TextPanelOp::ReplaceLast(entry));

        assert_eq!(entries, ["Level 1", "Pip hit again"].map(TextEntry::plain));
    }
}
