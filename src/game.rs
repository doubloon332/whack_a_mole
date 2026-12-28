// Game - manages the game state, i.e. moles, whacker, gameboard, run loop, etc

use crate::config::GameConfig;
use crate::hole::Hole;
use crate::message_format::{
    BoardLayout, BoardSnapshot, GameEvent, GamePanelOp, HoleSnapshot, PanelKind, PanelOps,
    PanelUpdate, RenderMessage,
};
use crate::mole::Mole;

use crossterm::event::{
    Event, EventStream, KeyCode, KeyEvent, KeyEventKind, MouseButton, MouseEvent, MouseEventKind,
};

use futures_util::StreamExt;
use ratatui::layout::Position;
use tokio::sync::{mpsc, watch};
use tokio::time;

use tracing;

use std::fs::File;
use std::io;
use std::io::{BufReader, prelude::*};
use std::time::{Duration, Instant};

use rand::random_range;
use rand::seq::IteratorRandom;

// game clock interval, short enough that the tallest mole art never skips a line
pub const GAME_TICK_DURATION_IN_MILLIS: u64 = 16;

// row of 3, row of 2, row of 3, like the classic
// by default 1 mole per hole, but could change
//  (if moles travel between holes eventually)
const GAME_DEFAULT_NUM_MOLES: u64 = 8;
const GAME_DEFAULT_NUM_HOLES: u64 = 8;
// the maximum is the most that fit an 80x24 terminal with a mound around every hole
const MIN_MOLES: u64 = 5;
const MAX_MOLES: u64 = 25;
pub const MIN_HOLES: u64 = 5;
pub const MAX_HOLES: u64 = 25;

const MOLE_NAME_FILE: &str = "./mole_names.txt";

#[derive(Debug)]
pub struct Game {
    exit: bool,
    tick_duration: u64,
    config: GameConfig,
    pub num_moles: u64,
    pub num_holes: u64,
    moles: Vec<Mole>,
    mole_names: Vec<String>,
    holes: Vec<Hole>,
    render_tx: mpsc::Sender<RenderMessage>,
    event_tx: mpsc::Sender<GameEvent>,
    layout_rx: watch::Receiver<BoardLayout>, // where Renderer last drew the holes
    shutdown_tx: watch::Sender<bool>,
    panel_update_buffer: Vec<RenderMessage>,
    event_buffer: Vec<GameEvent>,
}

impl Game {
    // create a new game
    pub fn new(
        config: GameConfig,
        game_tx: mpsc::Sender<RenderMessage>,
        event_tx: mpsc::Sender<GameEvent>,
        layout_rx: watch::Receiver<BoardLayout>,
        quit_tx: watch::Sender<bool>,
    ) -> Self {
        Self {
            exit: false,
            tick_duration: GAME_TICK_DURATION_IN_MILLIS,
            num_moles: GAME_DEFAULT_NUM_MOLES,
            num_holes: GAME_DEFAULT_NUM_HOLES,
            moles: init_moles(GAME_DEFAULT_NUM_MOLES, &config),
            config,
            mole_names: read_mole_names(MOLE_NAME_FILE),
            holes: init_holes(GAME_DEFAULT_NUM_HOLES),
            render_tx: game_tx,
            event_tx,
            layout_rx,
            shutdown_tx: quit_tx,
            panel_update_buffer: vec![],
            event_buffer: vec![],
        }
    }

    pub fn init(&mut self) {
        tracing::info!(
            "Init: Naming {} moles from pool of {} names and {} holes",
            self.num_moles,
            self.mole_names.len(),
            self.num_holes
        );
        self.name_and_assign_moles();
        self.queue_board_update();
        self.event_buffer.push(GameEvent::LevelStarted { level: 1 });
    }

    pub async fn run(mut self) -> Result<(), io::Error> {
        let mut interval = time::interval(Duration::from_millis(self.tick_duration));

        tracing::info!(
            "Entered Game::run() with tick interval {}ms",
            self.tick_duration
        );

        // create an event stream to handle keypresses
        let mut events = EventStream::new();

        // act on game tick or keypress, whichever comes first
        while !self.exit {
            tokio::select! {
                _ = interval.tick() => {
                    self.update_moles(Instant::now());
                    self.update_game_display().await?;
                    self.send_events().await;
                }
                maybe_event = events.next() => {
                    match maybe_event {
                        Some(Ok(event)) => self.handle_event(event),
                        Some(Err(e)) => return Err(e),
                        None => break, // stream ended
                    }
                }
            }
        }
        Ok(())
    }

    pub async fn update_game_display(&mut self) -> Result<(), io::Error> {
        for item in self.panel_update_buffer.drain(..) {
            if self.render_tx.send(item).await.is_err() {
                panic!("Render receiver dropped, quitting!")
            };
        }
        Ok(())
    }

    // tell the Journal what's happened since the last tick
    async fn send_events(&mut self) {
        for event in self.event_buffer.drain(..) {
            // the game is still playable without a Journal
            if let Err(e) = self.event_tx.send(event).await {
                tracing::warn!("Journal is gone, dropped {:?}", e.0);
            }
        }
    }

    // handle keypresses & any other events (from ratatui example code)
    fn handle_event(&mut self, event: Event) {
        match event {
            // check that the event is a key press event as crossterm also emits
            // key release and repeat events on Windows.
            Event::Key(key_event) if key_event.kind == KeyEventKind::Press => {
                self.handle_key_event(key_event)
            }
            Event::Mouse(mouse_event) => self.handle_mouse_event(mouse_event),
            Event::Resize(..) => self.panel_update_buffer.push(RenderMessage::Resize),
            _ => {}
        };
    }

    // for now a click only reports what's under it
    fn handle_mouse_event(&mut self, mouse_event: MouseEvent) {
        if mouse_event.kind == MouseEventKind::Down(MouseButton::Left) {
            let position = Position::new(mouse_event.column, mouse_event.row);
            match self.mole_at(position) {
                Some(index) => tracing::info!("Clicked on {}'s hole", self.moles[index].name),
                None => tracing::info!("Clicked at {position}, not on a hole"),
            }
        }
    }

    // index of the mole whose hole is at a screen position, whether or not the mole is showing
    fn mole_at(&self, position: Position) -> Option<usize> {
        let hole = self.layout_rx.borrow().hole_at(position)?;
        self.moles.iter().position(|mole| mole.hole_index == hole)
    }

    // handle keypresses (from ratatui example code)
    fn handle_key_event(&mut self, key_event: KeyEvent) {
        match key_event.code {
            KeyCode::Char('q' | 'Q') => self.shutdown(),
            KeyCode::Char('[') => {
                if self.num_moles > MIN_MOLES {
                    tracing::info!(
                        "Decreasing number of moles from {} to {}",
                        self.num_moles,
                        self.num_moles - 1
                    );
                    self.num_moles -= 1;
                    tracing::info!(
                        "Decreasing number of holes from {} to {}",
                        self.num_holes,
                        self.num_holes - 1
                    );
                    self.num_holes -= 1;
                    self.rebuild_board();
                } else {
                    tracing::info!(
                        "Tried to decrease number of moles but already at {} minimum!",
                        MIN_MOLES
                    )
                }
            }
            KeyCode::Char(']') => {
                if self.num_moles < MAX_MOLES {
                    tracing::info!(
                        "Increasing number of moles from {} to {}",
                        self.num_moles,
                        self.num_moles + 1
                    );
                    self.num_moles += 1;
                    tracing::info!(
                        "Increasing number of holes from {} to {}",
                        self.num_holes,
                        self.num_holes + 1
                    );
                    self.num_holes += 1;
                    self.rebuild_board();
                } else {
                    tracing::info!(
                        "Tried to increase number of moles but already at {} maximun!",
                        MAX_MOLES
                    )
                }
            }
            _ => {}
        }
    }

    // replace all moles & holes to match the current counts
    fn rebuild_board(&mut self) {
        self.moles = init_moles(self.num_moles, &self.config);
        self.holes = init_holes(self.num_holes);
        self.name_and_assign_moles();
        self.queue_board_update();
    }

    // raise or lower every mole that's moving, telling the Renderer if anything changed
    fn update_moles(&mut self, now: Instant) {
        let mut any_moved = false;
        for mole in &mut self.moles {
            any_moved |= mole.update(now);
        }
        if any_moved {
            self.queue_board_update();
        }
    }

    // queue the current board to be sent to the Renderer on the next tick
    fn queue_board_update(&mut self) {
        let mut holes: Vec<HoleSnapshot> = self
            .holes
            .iter()
            .map(|hole| HoleSnapshot {
                pos_x: hole.pos_x,
                pos_y: hole.pos_y,
                mole_height: 0.0,
            })
            .collect();
        for mole in &self.moles {
            holes[mole.hole_index].mole_height = mole.height;
        }

        self.panel_update_buffer
            .push(RenderMessage::Panel(PanelUpdate {
                target: PanelKind::Game,
                op: PanelOps::Game(GamePanelOp::Replace(BoardSnapshot { holes })),
            }));
    }

    // give each mole a name and put it in a hole
    fn name_and_assign_moles(&mut self) {
        tracing::info!(
            "Naming {} moles and assigning them to holes",
            self.num_moles
        );
        for i in 0..self.moles.len() {
            self.moles[i].name = self.get_mole_name();

            // assign the mole to a random unoccupied hole
            let mut rng = rand::rng();
            let chosen_hole = self
                .holes
                .iter()
                .enumerate()
                .filter(|(_, h)| !h.occupied)
                .map(|(i, _)| i)
                .choose(&mut rng);

            if let Some(index) = chosen_hole {
                self.moles[i].hole_index = index;
                self.holes[index].occupied = true;
                tracing::debug!(
                    "Assigned mole {} to hole at x/y {}/{}",
                    self.moles[i].name,
                    self.holes[index].pos_x,
                    self.holes[index].pos_y
                );
            }
        }
    }

    // get a random mole name from the list
    fn get_mole_name(&mut self) -> String {
        let index = rand::random_range(0..self.mole_names.len());
        let name = String::from(&self.mole_names[index]);

        // remove to prevent name re-use, re-up all names from file if we're out
        self.mole_names.remove(index);
        if self.mole_names.len() == 0 {
            tracing::info!("Ran out of mole names, reloading from {}", MOLE_NAME_FILE);
            self.mole_names = read_mole_names(MOLE_NAME_FILE);
        };

        name
    }

    fn shutdown(&mut self) {
        self.exit = true;
        let _ = self.shutdown_tx.send(true);
    }
}

// generate moles as set up in the config
fn init_moles(num_moles: u64, config: &GameConfig) -> Vec<Mole> {
    tracing::info!("Generating {} moles", num_moles);
    (0..num_moles).map(|_| Mole::new(config)).collect()
}

// generate holes
pub fn init_holes(num_holes: u64) -> Vec<Hole> {
    tracing::info!("Generating {} holes", num_holes);

    // top row width in holes - total number squared & rounded up
    let holes_wide = (num_holes as f64).sqrt().ceil() as u16;
    let mut holes = vec![];

    let mut x_count = 0;
    let mut y_count = 0;
    let mut odd_row = true;

    // create new holes with x/y logical position on the game board
    for n in 0..num_holes {
        holes.push(Hole::new(x_count, y_count));
        tracing::debug!(
            "Assigned hole #{} to x/y position {}/{}",
            n,
            x_count,
            y_count
        );
        if (odd_row && x_count == holes_wide - 1) {
            x_count = 0;
            y_count += 1;
            odd_row = false;
        } else if (!odd_row && x_count == holes_wide - 2) {
            x_count = 0;
            y_count += 1;
            odd_row = true;
        } else {
            x_count += 1;
        }
    }
    holes
}

fn read_mole_names(filename: &str) -> Vec<String> {
    tracing::info!("Reading mole names from file {}", filename);
    let file = File::open(filename).expect("Couldn't read mole name file {filename}");
    let buf = BufReader::new(file);
    buf.lines()
        .map(|l| l.expect("Couldn't parse line"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;
    use std::collections::HashSet;

    fn new_game() -> Game {
        let (render_tx, _) = mpsc::channel(1);
        let (event_tx, _) = mpsc::channel(1);
        let (_, layout_rx) = watch::channel(BoardLayout::default());
        let (shutdown_tx, _) = watch::channel(false);
        let mut game = Game::new(
            GameConfig::default(),
            render_tx,
            event_tx,
            layout_rx,
            shutdown_tx,
        );
        game.init();
        game
    }

    fn press(game: &mut Game, key: char) {
        game.handle_key_event(KeyCode::Char(key).into());
    }

    fn assert_each_mole_has_its_own_hole(game: &Game) {
        let used: HashSet<usize> = game.moles.iter().map(|m| m.hole_index).collect();
        assert_eq!(used.len(), game.moles.len());
        assert!(used.iter().all(|&i| game.holes[i].occupied));
    }

    #[test]
    fn mole_names_reload_when_exhausted() {
        let mut game = new_game();
        game.mole_names = vec![String::from("Last")];

        assert_eq!(game.get_mole_name(), "Last");

        assert!(!game.mole_names.is_empty());
    }

    #[test]
    fn q_quits_in_either_case() {
        for key in ['q', 'Q'] {
            let mut game = new_game();

            press(&mut game, key);

            assert!(game.exit, "{key} should quit");
        }
    }

    #[test]
    fn left_bracket_removes_a_mole_and_a_hole() {
        let mut game = new_game();

        press(&mut game, '[');

        assert_eq!(game.moles.len(), 7);
        assert_eq!(game.holes.len(), 7);
        assert_each_mole_has_its_own_hole(&game);
    }

    #[test]
    fn left_bracket_names_each_mole_once() {
        let mut game = new_game();
        let names_before = game.mole_names.len();

        press(&mut game, '[');

        assert_eq!(names_before - game.mole_names.len(), game.moles.len());
    }

    #[test]
    fn right_bracket_adds_a_mole_and_a_hole() {
        let mut game = new_game();

        press(&mut game, ']');

        assert_eq!(game.moles.len(), 9);
        assert_eq!(game.holes.len(), 9);
        assert_each_mole_has_its_own_hole(&game);
    }

    #[test]
    fn right_bracket_stops_at_the_most_holes_that_fit() {
        let mut game = new_game();

        for _ in 0..200 {
            press(&mut game, ']');
        }

        assert_eq!(game.moles.len(), 25);
        assert_eq!(game.holes.len(), 25);
    }

    #[test]
    fn right_bracket_at_maximum_leaves_moles_alone() {
        let mut game = new_game();
        game.num_moles = MAX_MOLES;
        let names_before = game.mole_names.len();

        press(&mut game, ']');

        assert_eq!(game.mole_names.len(), names_before);
    }

    // the most recent board queued for the Garden panel
    fn last_board(game: &Game) -> &BoardSnapshot {
        match game.panel_update_buffer.last() {
            Some(RenderMessage::Panel(PanelUpdate {
                target: PanelKind::Game,
                op: PanelOps::Game(GamePanelOp::Replace(board)),
            })) => board,
            other => panic!("expected a board update, got {other:?}"),
        }
    }

    #[test]
    fn init_queues_the_staggered_board_with_all_moles_down() {
        let game = new_game();

        let board = last_board(&game);

        let positions: Vec<_> = board.holes.iter().map(|h| (h.pos_x, h.pos_y)).collect();
        assert_eq!(
            positions,
            [
                (0, 0),
                (1, 0),
                (2, 0),
                (0, 1),
                (1, 1),
                (0, 2),
                (1, 2),
                (2, 2)
            ]
        );
        assert!(board.holes.iter().all(|h| h.mole_height == 0.0));
    }

    #[test]
    fn only_the_hole_whose_mole_is_rising_changes() {
        let mut game = new_game();
        let now = Instant::now();
        for mole in &mut game.moles {
            mole.stage_ends_at = now + Duration::from_secs(10);
        }
        game.moles[3].stage_ends_at = now;

        game.update_moles(now);
        let halfway = now + (game.moles[3].stage_ends_at - now) / 2;
        game.update_moles(halfway);

        let rising_hole = game.moles[3].hole_index;
        for (i, hole) in last_board(&game).holes.iter().enumerate() {
            let expected = if i == rising_hole { 0.5 } else { 0.0 };
            assert_eq!(hole.mole_height, expected, "hole {i}");
        }
    }

    #[test]
    fn no_update_is_queued_while_no_mole_is_moving() {
        let mut game = new_game();
        game.panel_update_buffer.clear();
        let now = Instant::now();
        for mole in &mut game.moles {
            mole.stage_ends_at = now + Duration::from_millis(1);
        }

        game.update_moles(now);

        assert!(game.panel_update_buffer.is_empty());
    }

    #[test]
    fn terminal_resize_is_passed_on_to_the_renderer() {
        let mut game = new_game();

        game.handle_event(Event::Resize(80, 24));

        assert!(matches!(
            game.panel_update_buffer.last(),
            Some(RenderMessage::Resize)
        ));
    }

    #[test]
    fn finds_the_mole_whose_hole_is_at_a_screen_position() {
        let mut game = new_game();
        let holes = (0..8).map(|i| Rect::new(i * 10, 0, 5, 3)).collect();
        let (_layout_tx, layout_rx) = watch::channel(BoardLayout { holes });
        game.layout_rx = layout_rx;

        let mole = game.mole_at((32, 1).into()).unwrap();

        assert_eq!(game.moles[mole].hole_index, 3);
        assert_eq!(game.mole_at((36, 1).into()), None, "between holes");
    }

    #[test]
    fn a_position_in_a_hole_that_was_just_removed_finds_no_mole() {
        let mut game = new_game();
        let holes = (0..8).map(|i| Rect::new(i * 10, 0, 5, 3)).collect();
        let (_layout_tx, layout_rx) = watch::channel(BoardLayout { holes });
        game.layout_rx = layout_rx;

        press(&mut game, '[');

        assert_eq!(game.mole_at((72, 1).into()), None);
    }

    #[tokio::test]
    async fn queued_events_are_sent_in_order() {
        let mut game = new_game();
        let (event_tx, mut event_rx) = mpsc::channel(2);
        game.event_tx = event_tx;
        game.event_buffer.push(GameEvent::Missed);

        game.send_events().await;

        assert_eq!(
            event_rx.recv().await,
            Some(GameEvent::LevelStarted { level: 1 })
        );
        assert_eq!(event_rx.recv().await, Some(GameEvent::Missed));
        assert!(game.event_buffer.is_empty());
    }

    #[test]
    fn brackets_queue_the_resized_board() {
        for (key, num_holes) in [('[', 7), (']', 9)] {
            let mut game = new_game();

            press(&mut game, key);

            assert_eq!(last_board(&game).holes.len(), num_holes);
        }
    }

    #[test]
    fn brackets_reset_the_board_at_any_stage() {
        for (key, num_holes) in [('[', 7), (']', 9)] {
            for stages_passed in 1..=4 {
                let mut game = new_game();
                for mole in &mut game.moles {
                    for _ in 0..stages_passed {
                        mole.update(mole.stage_ends_at);
                    }
                    let halfway = (mole.stage_ends_at - mole.stage_started_at) / 2;
                    mole.update(mole.stage_started_at + halfway);
                }

                press(&mut game, key);

                let holes = &last_board(&game).holes;
                assert_eq!(holes.len(), num_holes);
                assert!(holes.iter().all(|h| h.mole_height == 0.0));
                assert_each_mole_has_its_own_hole(&game);
            }
        }
    }
}
