// Game - manages the game state, i.e. moles, whacker, gameboard, run loop, etc

use crate::animation::START_DELAY;
use crate::card::Card;
use crate::config::{Difficulty, GARDEN_ROWS, GameConfig, MIN_MOLES, NUM_LEVELS};
use crate::hole::Hole;
use crate::message_format::{
    BoardLayout, BoardSnapshot, GameEvent, GamePanelOp, HoleSnapshot, Overlay, PanelKind, PanelOps,
    PanelUpdate, RenderMessage, is_same_card,
};
use crate::mole::{Mole, MoleStage};
use crate::whacker::Whacker;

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

use rand::rngs::SmallRng;
use rand::seq::IteratorRandom;

// game clock interval, short enough that the tallest mole art never skips a line
pub const GAME_TICK_DURATION_IN_MILLIS: u64 = 16;

// the maximum is the most that fit an 80x24 terminal with a mound around every hole
const MAX_MOLES: u64 = 25;
pub const MIN_HOLES: u64 = MIN_MOLES;
pub const MAX_HOLES: u64 = 25;

const MOLE_NAME_FILE: &str = "./mole_names.txt";

#[derive(Debug)]
pub struct Game {
    exit: bool,
    tick_duration: u64,
    difficulty: Difficulty,
    level: u32,
    overlay: Option<Overlay>, // the card on show; the game only runs while there isn't one
    card: Card,               // how that card is animated
    starts_at: Option<Instant>, // once a difficulty has been chosen on the start card
    config: GameConfig,
    score: u32,
    level_start_score: u32,
    whacks: u32,
    escapes: u32,
    pub num_moles: u64,
    pub num_holes: u64,
    moles: Vec<Mole>,
    mole_names: Vec<String>,
    holes: Vec<Hole>,
    whacker: Whacker,
    render_tx: mpsc::Sender<RenderMessage>,
    event_tx: mpsc::Sender<GameEvent>,
    layout_rx: watch::Receiver<BoardLayout>, // where Renderer last drew the holes
    shutdown_tx: watch::Sender<bool>,
    panel_update_buffer: Vec<RenderMessage>,
    event_buffer: Vec<GameEvent>,
    rng: SmallRng, // everything random comes from this, so that a seed always gives the same game
}

impl Game {
    // create a new game
    pub fn new(
        game_tx: mpsc::Sender<RenderMessage>,
        event_tx: mpsc::Sender<GameEvent>,
        layout_rx: watch::Receiver<BoardLayout>,
        quit_tx: watch::Sender<bool>,
        now: Instant,
        mut rng: SmallRng,
    ) -> Self {
        let difficulty = Difficulty::default();
        let config = GameConfig::for_level(difficulty, 1);
        Self {
            exit: false,
            tick_duration: GAME_TICK_DURATION_IN_MILLIS,
            difficulty,
            level: 1,
            overlay: None,
            card: Card::new(
                Overlay::Start {
                    selected: difficulty,
                },
                now,
            ),
            starts_at: None,
            score: 0,
            level_start_score: 0,
            whacks: 0,
            escapes: 0,
            num_moles: config.num_moles,
            num_holes: config.num_moles,
            moles: init_moles(config.num_moles, &config, now, &mut rng),
            holes: init_holes(config.num_moles),
            config,
            mole_names: read_mole_names(MOLE_NAME_FILE),
            whacker: Whacker::default(),
            render_tx: game_tx,
            event_tx,
            layout_rx,
            shutdown_tx: quit_tx,
            panel_update_buffer: vec![],
            event_buffer: vec![],
            rng,
        }
    }

    pub fn init(&mut self, now: Instant) {
        tracing::debug!(
            "Init: Naming {} moles from pool of {} names and {} holes",
            self.num_moles,
            self.mole_names.len(),
            self.num_holes
        );
        self.name_and_assign_moles();
        let selected = self.difficulty;
        self.show_overlay(Overlay::Start { selected }, now);
    }

    // stop the game & show a card until the player moves on
    fn show_overlay(&mut self, overlay: Overlay, now: Instant) {
        self.overlay = Some(overlay);
        self.card = Card::new(overlay, now);
        self.whacker.stop_swing();
        self.panel_update_buffer
            .push(RenderMessage::Overlay(self.overlay));
        self.queue_board_update();
    }

    // whack a difficulty's mole on the start card, to start a game once it has reacted
    fn choose(&mut self, difficulty: Difficulty, now: Instant) {
        self.select(difficulty, now);
        self.card.whack(difficulty, now);
        self.starts_at = Some(now + START_DELAY);
        tracing::info!(
            difficulty = difficulty.name(),
            state = "chosen",
            result = "level 1 once its mole is whacked"
        );
    }

    fn start_game(&mut self, difficulty: Difficulty, now: Instant) {
        self.starts_at = None;
        self.difficulty = difficulty;
        self.score = 0;
        self.start_level(1, now);
    }

    // take away any card & start a level, keeping the score so far
    fn start_level(&mut self, level: u32, now: Instant) {
        self.level = level;
        self.level_start_score = self.score;
        self.config = GameConfig::for_level(self.difficulty, level);
        self.num_moles = self.config.num_moles;
        self.num_holes = self.config.num_moles;
        self.overlay = None;
        self.panel_update_buffer.push(RenderMessage::Overlay(None));
        self.replace_board(now);
        self.event_buffer.push(GameEvent::LevelStarted { level });
        tracing::info!(
            level,
            state = "started",
            moles = self.num_moles,
            to_whack = self.config.whacks_to_clear,
            escapes_allowed = self.config.max_escapes
        );
    }

    // the only place that looks at the real clock, so that a play test can run on a simulated one
    pub async fn run(mut self) -> Result<(), io::Error> {
        let mut interval = time::interval(Duration::from_millis(self.tick_duration));

        tracing::debug!(
            "Entered Game::run() with tick interval {}ms",
            self.tick_duration
        );

        // create an event stream to handle keypresses
        let mut events = EventStream::new();

        // act on game tick or keypress, whichever comes first
        while !self.exit {
            tokio::select! {
                _ = interval.tick() => self.tick(Instant::now()).await?,
                maybe_event = events.next() => {
                    match maybe_event {
                        Some(Ok(event)) => self.handle_event(event, Instant::now()),
                        Some(Err(e)) => return Err(e),
                        None => break, // stream ended
                    }
                }
            }
        }
        Ok(())
    }

    // move everything on to the present & tell the other tasks about it
    pub async fn tick(&mut self, now: Instant) -> Result<(), io::Error> {
        self.update_board(now);
        self.update_game_display().await?;
        self.send_events().await;
        Ok(())
    }

    pub async fn update_game_display(&mut self) -> Result<(), io::Error> {
        if self.panel_update_buffer.is_empty() {
            return Ok(());
        }
        // sent as one, so that a card is never drawn without its board or the other way round
        let messages = std::mem::take(&mut self.panel_update_buffer);
        if self
            .render_tx
            .send(RenderMessage::Tick(messages))
            .await
            .is_err()
        {
            panic!("Render receiver dropped, quitting!")
        };
        Ok(())
    }

    // tell the Journal what's happened since the last tick
    async fn send_events(&mut self) {
        for event in self.event_buffer.drain(..) {
            tracing::debug!(
                ?event,
                room_for = self.event_tx.capacity(),
                "Sending to Journal:"
            );
            // the game is still playable without a Journal
            if let Err(e) = self.event_tx.send(event).await {
                tracing::warn!("Journal is gone, dropped {:?}", e.0);
            }
        }
    }

    // handle keypresses & any other events (from ratatui example code)
    pub fn handle_event(&mut self, event: Event, now: Instant) {
        match event {
            // check that the event is a key press event as crossterm also emits
            // key release and repeat events on Windows.
            Event::Key(key_event) if key_event.kind == KeyEventKind::Press => {
                self.handle_key_event(key_event, now)
            }
            Event::Mouse(mouse_event) => self.handle_mouse_event(mouse_event, now),
            Event::Resize(..) => self.panel_update_buffer.push(RenderMessage::Resize),
            _ => {}
        };
    }

    fn handle_mouse_event(&mut self, mouse_event: MouseEvent, now: Instant) {
        // the whacker is only redrawn on the next tick, however many times the mouse moves before then,
        // and not at all while a card is up, but it has to be in the right place afterwards
        let position = Position::new(mouse_event.column, mouse_event.row);
        self.whacker.move_to(position);

        // everything traced until this returns is part of the click
        let is_click = mouse_event.kind == MouseEventKind::Down(MouseButton::Left);
        let (column, row) = (position.x, position.y);
        let _click = is_click.then(|| tracing::info_span!("Click", column, row).entered());
        if !is_click {
            tracing::trace!(column, row, "Mouse {:?}", mouse_event.kind);
        }

        // the player can't have aimed at something that hasn't been drawn yet
        if !is_same_card(self.layout_rx.borrow().overlay, self.overlay) {
            if is_click {
                tracing::info!("ignored, Renderer hasn't drawn this screen yet");
            }
            return;
        }
        if let Some(overlay) = self.overlay {
            self.handle_overlay_mouse(overlay, mouse_event, now);
            return;
        }
        if self.finishing_level() {
            if is_click {
                tracing::info!("ignored, the level's already cleared");
            }
            return;
        }

        let in_garden = self.layout_rx.borrow().garden.contains(position);
        if in_garden && is_click {
            let target = self.mole_at(position);
            if target.is_none() {
                tracing::info!("no hole there, just a swing");
            }
            let hit = target.is_some_and(|index| self.whack(index, now));
            self.whacker.swing(position, hit, now);
        }
    }

    // bring the whacker down on a mole's hole, returning whether it hit; a hit counts as soon as the
    // mole starts to rise, which is a little before its first line is drawn
    fn whack(&mut self, index: usize, now: Instant) -> bool {
        let mole = &mut self.moles[index];
        if mole.stage == MoleStage::Whacked {
            tracing::info!(
                hole = mole.hole_index,
                result = "ignored, it's just been whacked"
            );
            return false; // it's had enough
        }
        if mole.height == 0.0 {
            tracing::info!(
                hole = mole.hole_index,
                mole = %mole.name,
                stage = ?mole.stage,
                result = "missed"
            );
            self.event_buffer.push(GameEvent::Missed);
            return false;
        }

        let damage = self.config.whacker_damage;
        mole.hit(damage, now);
        tracing::info!(
            hole = mole.hole_index,
            mole = %mole.name,
            stage = ?mole.stage,
            result = if mole.hp == 0 { "whacked" } else { "hit" },
            hp_left = (mole.hp > 0).then_some(mole.hp),
        );
        self.event_buffer.push(GameEvent::MoleHit {
            name: mole.name.clone(),
            damage,
            hp_left: mole.hp,
        });
        if mole.hp == 0 {
            self.event_buffer.push(GameEvent::MoleWhacked {
                name: mole.name.clone(),
            });
            self.score = self.score.saturating_add(self.config.points_per_whack);
            self.whacks += 1;
            let name = self.get_mole_name();
            self.moles[index].replace_whacked(&self.config, name, now);
            self.queue_board_update();
        }
        true
    }

    // for a play test to check on them; players only see what the Renderer draws
    pub fn moles(&self) -> &[Mole] {
        &self.moles
    }

    // index of the mole whose hole is at a screen position, whether or not the mole is showing
    fn mole_at(&self, position: Position) -> Option<usize> {
        let hole = self.layout_rx.borrow().hole_at(position)?;
        self.moles.iter().position(|mole| mole.hole_index == hole)
    }

    // handle keypresses (from ratatui example code)
    fn handle_key_event(&mut self, key_event: KeyEvent, now: Instant) {
        if let KeyCode::Char('q' | 'Q') = key_event.code {
            self.shutdown();
        } else if let Some(overlay) = self.overlay {
            self.handle_overlay_key(overlay, key_event.code, now);
        }
    }

    // keys while a card is up
    fn handle_overlay_key(&mut self, overlay: Overlay, key: KeyCode, now: Instant) {
        if self.starts_at.is_some() {
            return; // the choice has been made
        }
        match (overlay, key) {
            (Overlay::Start { selected }, KeyCode::Enter) => self.choose(selected, now),
            (Overlay::LevelCleared { level }, KeyCode::Enter) => self.start_level(level + 1, now),
            (Overlay::Won { .. } | Overlay::Lost { .. }, KeyCode::Enter) => {
                let selected = self.difficulty;
                self.show_overlay(Overlay::Start { selected }, now);
            }
            (Overlay::Start { selected }, _) => self.handle_choosing_key(selected, key, now),
            _ => {}
        }
    }

    // arrows & number keys on the start card
    fn handle_choosing_key(&mut self, selected: Difficulty, key: KeyCode, now: Instant) {
        let current = Difficulty::ALL.iter().position(|d| *d == selected);
        let chosen = match key {
            KeyCode::Left | KeyCode::Up => current.and_then(|i| i.checked_sub(1)),
            KeyCode::Right | KeyCode::Down => current.map(|i| i + 1),
            KeyCode::Char('1') => Some(0),
            KeyCode::Char('2') => Some(1),
            KeyCode::Char('3') => Some(2),
            _ => None,
        };
        if let Some(&difficulty) = chosen.and_then(|i| Difficulty::ALL.get(i)) {
            self.select(difficulty, now);
        }
    }

    // select a difficulty on the start card, unless it already is
    fn select(&mut self, selected: Difficulty, now: Instant) {
        let overlay = Some(Overlay::Start { selected });
        if self.overlay != overlay {
            self.overlay = overlay;
            self.card.choose(selected, now);
            self.panel_update_buffer
                .push(RenderMessage::Overlay(overlay));
        }
    }

    // the mouse while a card is up; only the start card has anything to point at
    fn handle_overlay_mouse(&mut self, overlay: Overlay, mouse_event: MouseEvent, now: Instant) {
        let Overlay::Start { .. } = overlay else {
            return;
        };
        if self.starts_at.is_some() {
            return;
        }
        let position = Position::new(mouse_event.column, mouse_event.row);
        let Some(difficulty) = self.layout_rx.borrow().choice_at(position) else {
            return;
        };
        match mouse_event.kind {
            MouseEventKind::Down(MouseButton::Left) => self.choose(difficulty, now),
            MouseEventKind::Moved | MouseEventKind::Drag(_) => self.select(difficulty, now),
            _ => {}
        }
    }

    // restart the level with a different number of moles & holes, or as near to it as fits
    #[allow(dead_code)] // nothing sets this yet; it's kept for custom games
    fn set_num_moles(&mut self, num_moles: u64, now: Instant) {
        let num_moles = num_moles.clamp(MIN_MOLES, MAX_MOLES);
        if num_moles == self.num_moles {
            return;
        }
        tracing::info!(
            "Changing number of moles & holes from {} to {num_moles}",
            self.num_moles
        );
        self.num_moles = num_moles;
        self.num_holes = num_moles;
        self.score = self.level_start_score;
        self.replace_board(now);
    }

    // replace all moles & holes to match the current counts
    fn replace_board(&mut self, now: Instant) {
        self.whacks = 0;
        self.escapes = 0;
        self.moles = init_moles(self.num_moles, &self.config, now, &mut self.rng);
        self.holes = init_holes(self.num_holes);
        self.whacker.stop_swing();
        self.name_and_assign_moles();
        self.queue_board_update();
    }

    fn finishing_level(&self) -> bool {
        self.overlay.is_none() && self.whacks >= self.config.whacks_to_clear
    }

    fn has_lost(&self) -> bool {
        self.escapes >= self.config.max_escapes
    }

    // move the whacker & every mole on to the present, telling the Renderer if anything changed
    fn update_board(&mut self, now: Instant) {
        if let Some(overlay) = self.overlay {
            if let Overlay::Start { selected } = overlay {
                if self.starts_at.is_some_and(|starts_at| now >= starts_at) {
                    self.start_game(selected, now);
                    return;
                }
                self.card.point_at(self.whacker.mouse());
            }
            if self.card.update(now) {
                self.panel_update_buffer
                    .push(RenderMessage::Card(self.card.snapshot));
            }
            return;
        }
        let garden = self.layout_rx.borrow().garden;
        let mut board_changed = self.whacker.update(now, garden);
        // The click settles the level before this tick's escapes. Only finish the reactions.
        if self.finishing_level() {
            for mole in &mut self.moles {
                if mole.stage == MoleStage::Whacked {
                    mole.update(now);
                } else {
                    mole.update_saucepan(now);
                }
            }
            if self.whacker.is_swinging()
                || self.moles.iter().any(|m| m.stage == MoleStage::Whacked)
            {
                self.queue_board_update();
            } else if self.level == NUM_LEVELS {
                tracing::info!(
                    level = self.level,
                    state = "cleared",
                    result = "game won, moles paused"
                );
                self.event_buffer.push(GameEvent::Won);
                self.show_overlay(Overlay::Won { score: self.score }, now);
            } else {
                tracing::info!(
                    level = self.level,
                    state = "cleared",
                    result = "show card, moles paused"
                );
                self.event_buffer.push(GameEvent::LevelCleared);
                self.show_overlay(Overlay::LevelCleared { level: self.level }, now);
            }
            return;
        }
        for index in 0..self.moles.len() {
            let mut update = self.moles[index].update(now);
            board_changed |= update.looks_changed;
            // more than once only if this tick is very late
            while update.escaped {
                self.replace_escaped(index);
                update = self.moles[index].update(now);
            }
        }
        if self.has_lost() {
            tracing::info!(
                level = self.level,
                state = "lost",
                escapes = self.escapes,
                result = "show card, moles paused"
            );
            self.event_buffer.push(GameEvent::Lost);
            let (level, score) = (self.level, self.score);
            self.show_overlay(Overlay::Lost { level, score }, now);
        } else if board_changed {
            self.queue_board_update();
        }
    }

    // count a mole that's got away for good, and let another have its hole
    fn replace_escaped(&mut self, index: usize) {
        self.escapes += 1;
        let mole = &self.moles[index];
        tracing::info!(
            hole = mole.hole_index,
            mole = %mole.name,
            state = "escaped",
            escapes_left = self.config.max_escapes.saturating_sub(self.escapes)
        );
        self.event_buffer.push(GameEvent::MoleEscaped {
            name: mole.name.clone(),
        });
        let name = self.get_mole_name();
        self.moles[index].replace_escaped(&self.config, name);
    }

    // queue the current board to be sent to the Renderer on the next tick, in place of any board
    // still waiting, as that one is already out of date
    fn queue_board_update(&mut self) {
        self.panel_update_buffer.retain(|message| {
            !matches!(
                message,
                RenderMessage::Panel(PanelUpdate {
                    target: PanelKind::Game,
                    ..
                })
            )
        });

        let mut holes: Vec<HoleSnapshot> = self
            .holes
            .iter()
            .map(|hole| HoleSnapshot {
                pos_x: hole.pos_x,
                pos_y: hole.pos_y,
                ..HoleSnapshot::default()
            })
            .collect();
        for mole in &self.moles {
            let hole = &mut holes[mole.hole_index];
            hole.mole_height = mole.height;
            hole.mole_look = mole.look;
            hole.flying_saucepan = mole.flying_saucepan;
            hole.leaving = mole.leaving;
        }

        self.panel_update_buffer
            .push(RenderMessage::Panel(PanelUpdate {
                target: PanelKind::Game,
                op: PanelOps::Game(GamePanelOp::Replace(BoardSnapshot {
                    holes,
                    level: self.level,
                    whacks: self.whacks,
                    whacks_to_clear: self.config.whacks_to_clear,
                    score: self.score,
                    escapes: self.escapes,
                    max_escapes: self.config.max_escapes,
                    points_per_whack: self.config.points_per_whack,
                    whacker: self.whacker.snapshot.filter(|_| self.overlay.is_none()),
                })),
            }));
    }

    // give each mole a name and put it in a hole
    fn name_and_assign_moles(&mut self) {
        tracing::debug!(
            "Naming {} moles and assigning them to holes",
            self.num_moles
        );
        for i in 0..self.moles.len() {
            self.moles[i].name = self.get_mole_name();

            // assign the mole to a random unoccupied hole
            let chosen_hole = self
                .holes
                .iter()
                .enumerate()
                .filter(|(_, h)| !h.occupied)
                .map(|(i, _)| i)
                .choose(&mut self.rng);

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
        let index = self.pick_unused_name().unwrap_or_else(|| {
            tracing::debug!("Ran out of mole names, reloading from {}", MOLE_NAME_FILE);
            self.mole_names = read_mole_names(MOLE_NAME_FILE);
            self.pick_unused_name()
                .expect("there should be more names than moles")
        });

        // remove to prevent name re-use
        self.mole_names.swap_remove(index)
    }

    // index of a random name that no mole on the board has
    fn pick_unused_name(&mut self) -> Option<usize> {
        (0..self.mole_names.len())
            .filter(|&i| {
                self.moles
                    .iter()
                    .all(|mole| mole.name != self.mole_names[i])
            })
            .choose(&mut self.rng)
    }

    fn shutdown(&mut self) {
        self.exit = true;
        let _ = self.shutdown_tx.send(true);
    }
}

// generate moles as set up in the config
fn init_moles(num_moles: u64, config: &GameConfig, now: Instant, rng: &mut SmallRng) -> Vec<Mole> {
    tracing::debug!("Generating {} moles", num_moles);
    (0..num_moles)
        .map(|_| Mole::new(config, now, rng))
        .collect()
}

// generate holes, with each row centered on the widest one
pub fn init_holes(num_holes: u64) -> Vec<Hole> {
    tracing::debug!("Generating {} holes", num_holes);

    let rows = GARDEN_ROWS[num_holes as usize];
    let widest = rows.iter().copied().max().unwrap_or(0);
    let mut holes = vec![];
    for (y, &width) in (0..).zip(rows) {
        for i in 0..width {
            let x = widest - width + 2 * i;
            tracing::debug!("Assigned hole #{} to x/y position {}/{}", holes.len(), x, y);
            holes.push(Hole::new(x, y));
        }
    }
    holes
}

fn read_mole_names(filename: &str) -> Vec<String> {
    tracing::debug!("Reading mole names from file {}", filename);
    let file = File::open(filename).expect("Couldn't read mole name file {filename}");
    let buf = BufReader::new(file);
    buf.lines()
        .map(|l| l.expect("Couldn't parse line"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::{SAUCEPAN_FRAME, SWING_FALL, WHACKED_FRAME, WHACKED_FRAMES, WINCE};
    use crate::message_format::{Impact, MoleLook};
    use crate::tracing_layer::testing::Listener;
    use rand::SeedableRng;
    use ratatui::layout::Rect;
    use std::collections::HashSet;

    // Hard starts with the eight holes used in the layout tests, but these moles have no saucepans, so
    // two hits are enough
    fn new_game() -> Game {
        let mut game = waiting_game();
        game.start_game(Difficulty::Hard, Instant::now());
        game.config.has_saucepans = false;
        game.config.mole_hp = 100;
        for mole in &mut game.moles {
            let stage_ends_at = mole.stage_ends_at;
            *mole = Mole {
                name: mole.name.clone(),
                hole_index: mole.hole_index,
                stage_ends_at,
                ..new_mole(&game.config)
            };
        }
        game
    }

    fn new_mole(config: &GameConfig) -> Mole {
        Mole::new(config, Instant::now(), &mut rand::make_rng())
    }

    // let the mole chosen on the start card finish reacting
    fn finish_choosing(game: &mut Game) {
        game.update_board(Instant::now() + START_DELAY);
    }

    // a game that's still showing the start card
    fn waiting_game() -> Game {
        game_at(Instant::now(), rand::make_rng())
    }

    fn game_at(now: Instant, rng: SmallRng) -> Game {
        let (render_tx, _) = mpsc::channel(1);
        let (event_tx, _) = mpsc::channel(1);
        let (_, layout_rx) = watch::channel(BoardLayout::default());
        let (shutdown_tx, _) = watch::channel(false);
        let mut game = Game::new(render_tx, event_tx, layout_rx, shutdown_tx, now, rng);
        game.init(now);
        game
    }

    fn target_game() -> Game {
        let mut game = new_game();
        game.moles.truncate(1);
        game.moles[0].hole_index = 0;
        game.moles[0].name = "Pip".into();
        game.layout_rx = watch::channel(BoardLayout {
            garden: Rect::new(1, 1, 20, 10),
            holes: vec![Rect::new(1, 1, 5, 3)],
            ..BoardLayout::default()
        })
        .1;
        game.event_buffer.clear();
        game
    }

    fn mouse(game: &mut Game, kind: MouseEventKind, column: u16, row: u16) {
        let event = MouseEvent {
            kind,
            column,
            row,
            modifiers: crossterm::event::KeyModifiers::NONE,
        };
        game.handle_event(Event::Mouse(event), Instant::now());
    }

    fn click(game: &mut Game, column: u16) {
        mouse(game, MouseEventKind::Down(MouseButton::Left), column, 2);
    }

    // a game whose only mole has just finished rising
    fn raised_game() -> Game {
        let mut game = target_game();
        game.moles[0].stage_ends_at = Instant::now() - game.moles[0].timings.rise;
        game.update_board(Instant::now());
        assert_eq!(game.moles[0].stage, MoleStage::Up);
        game.panel_update_buffer.clear();
        game
    }

    // the start card, with the difficulties drawn side by side
    fn choosing_game() -> Game {
        let mut game = waiting_game();
        game.layout_rx = watch::channel(BoardLayout {
            garden: Rect::new(0, 0, 30, 10),
            choices: (0..3).map(|i| Rect::new(i * 10, 0, 8, 5)).collect(),
            overlay: game.overlay,
            ..BoardLayout::default()
        })
        .1;
        game.panel_update_buffer.clear();
        game
    }

    fn selected(game: &Game) -> Difficulty {
        match game.overlay {
            Some(Overlay::Start { selected }) => selected,
            other => panic!("expected the start card, got {other:?}"),
        }
    }

    #[test]
    fn arrows_move_the_selection_and_stop_at_the_ends() {
        use Difficulty::*;
        for (back, forward) in [
            (KeyCode::Left, KeyCode::Right),
            (KeyCode::Up, KeyCode::Down),
        ] {
            let mut game = choosing_game();
            for (key, expected) in [
                (forward, Hard),
                (forward, Hard),
                (back, Medium),
                (back, Easy),
                (back, Easy),
            ] {
                game.handle_key_event(key.into(), Instant::now());
                assert_eq!(selected(&game), expected);
            }
        }
    }

    #[test]
    fn number_keys_select_a_difficulty_without_starting() {
        let mut game = choosing_game();
        for (key, difficulty) in ['3', '1', '2'].into_iter().zip([
            Difficulty::Hard,
            Difficulty::Easy,
            Difficulty::Medium,
        ]) {
            press(&mut game, key);
            assert_eq!(selected(&game), difficulty);
        }
        for key in ['0', '4', 'x'] {
            press(&mut game, key);
            assert_eq!(selected(&game), Difficulty::Medium);
        }
    }

    #[test]
    fn moving_the_mouse_over_a_difficulty_selects_it_and_tells_the_renderer_once() {
        let mut game = choosing_game();

        for column in [22, 23, 24] {
            mouse(&mut game, MouseEventKind::Moved, column, 2);
        }
        mouse(&mut game, MouseEventKind::Moved, 9, 2); // between two of them

        assert_eq!(selected(&game), Difficulty::Hard);
        assert!(matches!(
            game.panel_update_buffer[..],
            [RenderMessage::Overlay(Some(Overlay::Start {
                selected: Difficulty::Hard
            }))]
        ));
    }

    #[test]
    fn only_a_left_click_on_a_difficulty_starts_it() {
        let mut game = choosing_game();
        click(&mut game, 9);
        mouse(&mut game, MouseEventKind::Down(MouseButton::Left), 2, 8);
        mouse(&mut game, MouseEventKind::Down(MouseButton::Right), 2, 2);
        assert!(game.overlay.is_some());
        assert!(game.event_buffer.is_empty());

        click(&mut game, 2);
        finish_choosing(&mut game);

        assert_eq!(game.overlay, None);
        assert_eq!(game.difficulty, Difficulty::Easy);
    }

    #[test]
    fn the_chosen_mole_is_whacked_before_the_game_starts() {
        let choose: [fn(&mut Game); 2] = [
            |game| click(game, 22),
            |game| {
                press(game, '3');
                game.handle_key_event(KeyCode::Enter.into(), Instant::now());
            },
        ];
        for choose in choose {
            let mut game = choosing_game();
            let before = Instant::now();
            choose(&mut game);

            // nothing changes its mind now
            click(&mut game, 2);
            mouse(&mut game, MouseEventKind::Moved, 2, 2);
            press(&mut game, '1');
            game.handle_key_event(KeyCode::Enter.into(), Instant::now());
            game.update_board(before + START_DELAY - Duration::from_millis(1));

            assert_eq!(selected(&game), Difficulty::Hard);
            assert!(game.card.snapshot.whacked_for.is_some());
            assert!(game.event_buffer.is_empty(), "no level has started");

            finish_choosing(&mut game);

            assert_eq!(game.overlay, None);
            assert_eq!(game.difficulty, Difficulty::Hard);
            assert_eq!(game.event_buffer, [GameEvent::LevelStarted { level: 1 }]);
        }
    }

    #[test]
    fn the_start_card_can_be_used_again_after_a_game() {
        let mut game = choosing_game();
        click(&mut game, 2);
        finish_choosing(&mut game);
        let start = Overlay::Start {
            selected: Difficulty::Easy,
        };
        game.show_overlay(start, Instant::now());

        press(&mut game, '3');
        game.update_board(Instant::now() + START_DELAY);

        assert_eq!(selected(&game), Difficulty::Hard);
    }

    #[test]
    fn the_start_card_knows_where_the_mouse_is() {
        let mut game = choosing_game();
        mouse(&mut game, MouseEventKind::Moved, 9, 7);

        game.update_board(Instant::now());

        let mouse = Some(Position::new(9, 7));
        assert_eq!(game.card.snapshot.mouse, mouse);
    }

    #[test]
    fn moles_on_hard_take_three_hits_and_the_first_sends_a_saucepan_flying() {
        let mut game = target_game();
        game.start_game(Difficulty::Hard, Instant::now());
        let index = game.moles.iter().position(|m| m.hole_index == 0).unwrap();
        let up = game.moles[index].stage_ends_at + game.moles[index].timings.rise;
        game.update_board(up);
        assert_eq!(last_board(&game).holes[0].mole_look, MoleLook::InSaucepan);

        game.whack(index, up);
        game.update_board(up);
        let hole = &last_board(&game).holes[0];
        assert_eq!(hole.mole_look, MoleLook::Wincing);
        assert_eq!(hole.flying_saucepan, Some(0));
        game.whack(index, up);
        assert_eq!(game.whacks, 0);
        game.whack(index, up);
        assert_eq!(game.whacks, 1);
    }

    #[test]
    fn a_saucepan_does_not_hang_in_the_air_after_the_last_whack() {
        let mut game = raised_game();
        game.whacks = game.config.whacks_to_clear - 1;
        let now = Instant::now();
        let mut other = new_mole(&GameConfig::for_level(Difficulty::Hard, 1));
        other.hole_index = 1;
        other.hit(50, now);
        game.moles.push(other);
        game.whack(0, now);
        game.whack(0, now);

        for frame in 0..3 {
            game.update_board(now + SAUCEPAN_FRAME * frame);
            let holes = &last_board(&game).holes;
            assert_eq!(holes[1].flying_saucepan, Some(frame));
        }
    }

    #[test]
    fn the_journal_is_told_when_a_level_is_cleared() {
        let mut game = raised_game();
        game.whacks = game.config.whacks_to_clear;

        game.update_board(Instant::now());

        assert_eq!(game.overlay, Some(Overlay::LevelCleared { level: 1 }));
        assert_eq!(game.event_buffer, [GameEvent::LevelCleared]);
    }

    #[test]
    fn only_moving_the_mouse_selects_a_difficulty() {
        for kind in [
            MouseEventKind::ScrollUp,
            MouseEventKind::ScrollDown,
            MouseEventKind::Down(MouseButton::Right),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            let mut game = choosing_game();
            mouse(&mut game, kind, 22, 2);
            assert_eq!(selected(&game), Difficulty::Medium, "{kind:?}");
        }
        for kind in [
            MouseEventKind::Moved,
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::Drag(MouseButton::Right),
        ] {
            let mut game = choosing_game();
            mouse(&mut game, kind, 22, 2);
            assert_eq!(selected(&game), Difficulty::Hard, "{kind:?}");
        }
    }

    #[test]
    fn clicks_do_nothing_until_the_new_garden_has_been_drawn() {
        let mut game = choosing_game();
        click(&mut game, 2);
        finish_choosing(&mut game);
        game.event_buffer.clear();

        // the garden was already in the layout behind the start card
        click(&mut game, 2);
        game.update_board(Instant::now() + SWING_FALL);
        let whacker = last_board(&game).whacker.unwrap();
        assert_eq!((whacker.lift, whacker.impact), (1.0, None));
        assert!(game.event_buffer.is_empty());

        let layout = BoardLayout {
            garden: Rect::new(0, 0, 30, 10),
            ..BoardLayout::default()
        };
        game.layout_rx = watch::channel(layout).1;
        click(&mut game, 2);
        assert!(!landing(&mut game).hit);
    }

    #[test]
    fn the_mouse_does_nothing_to_a_start_card_that_has_not_been_drawn_again() {
        let mut game = choosing_game();
        let layout = BoardLayout {
            overlay: Some(Overlay::Won { score: 1 }),
            ..game.layout_rx.borrow().clone()
        };
        game.layout_rx = watch::channel(layout).1;

        mouse(&mut game, MouseEventKind::Moved, 22, 2);
        assert_eq!(selected(&game), Difficulty::Medium);
        click(&mut game, 22);
        assert_eq!(selected(&game), Difficulty::Medium);
    }

    #[tokio::test]
    async fn a_card_and_the_board_behind_it_are_sent_as_one_message() {
        let mut game = waiting_game();
        let (render_tx, mut render_rx) = mpsc::channel(8);
        game.render_tx = render_tx;

        game.update_game_display().await.unwrap();
        game.update_game_display().await.unwrap(); // nothing new

        let Ok(RenderMessage::Tick(messages)) = render_rx.try_recv() else {
            panic!("expected everything from the tick");
        };
        assert!(matches!(
            messages[..],
            [
                RenderMessage::Overlay(Some(Overlay::Start { .. })),
                RenderMessage::Panel(_)
            ]
        ));
        assert!(render_rx.try_recv().is_err());
    }

    #[test]
    fn the_mouse_does_nothing_to_the_other_cards() {
        for overlay in [
            Overlay::LevelCleared { level: 1 },
            Overlay::Won { score: 1 },
            Overlay::Lost { level: 1, score: 1 },
        ] {
            let mut game = choosing_game();
            game.show_overlay(overlay, Instant::now());
            let layout = BoardLayout {
                overlay: Some(overlay),
                ..game.layout_rx.borrow().clone()
            };
            game.layout_rx = watch::channel(layout).1;

            click(&mut game, 2);

            assert_eq!(game.overlay, Some(overlay));
            assert!(game.event_buffer.is_empty());
        }
    }

    #[test]
    fn the_spade_is_already_at_the_mouse_when_a_click_starts_the_game() {
        let mut game = choosing_game();
        click(&mut game, 2);
        finish_choosing(&mut game);
        let garden = Rect::new(1, 1, 20, 10);
        game.layout_rx = watch::channel(BoardLayout {
            garden,
            ..BoardLayout::default()
        })
        .1;

        game.update_board(Instant::now());

        let whacker = last_board(&game).whacker.unwrap();
        assert_eq!(whacker.mouse, Position::new(2, 2));
    }

    #[test]
    fn a_card_is_animated_while_it_is_up_and_not_after() {
        let is_card = |message: &RenderMessage| matches!(message, RenderMessage::Card(_));
        let mut game = choosing_game();

        game.update_board(Instant::now() + Duration::from_millis(100));
        assert!(game.panel_update_buffer.iter().any(is_card));

        game.start_game(Difficulty::Easy, Instant::now());
        game.panel_update_buffer.clear();
        game.update_board(Instant::now() + Duration::from_millis(200));
        assert!(!game.panel_update_buffer.iter().any(is_card));
    }

    #[test]
    fn the_spade_follows_the_mouse_without_swinging_again_after_the_last_whack() {
        let mut game = raised_game();
        game.whacks = game.config.whacks_to_clear - 1;
        click(&mut game, 2);
        click(&mut game, 2);
        let now = game.moles[0].stage_started_at;

        click(&mut game, 10);
        mouse(&mut game, MouseEventKind::Moved, 12, 4);
        game.update_board(now + SWING_FALL);

        let spade = last_board(&game).whacker.unwrap();
        assert_eq!(spade.mouse, Position::new(12, 4));
        assert_eq!(spade.target, Position::new(2, 2));
        assert!(spade.impact.unwrap().hit);
    }

    #[test]
    fn the_card_waits_for_a_swing_that_outlasts_the_reaction() {
        use crate::animation::{SWING_LIFT, SWING_REST};

        let mut game = raised_game();
        game.whacks = game.config.whacks_to_clear - 1;
        click(&mut game, 2);
        click(&mut game, 2);
        let now = game.moles[0].stage_started_at;
        // Shorten just this reaction so the mole disappears at impact.
        game.moles[0].stage_ends_at = now + SWING_FALL;
        let end = now + SWING_FALL + SWING_REST + SWING_LIFT;
        game.update_board(end - Duration::from_millis(1));
        assert_eq!(game.moles[0].stage, MoleStage::Down);
        assert_eq!(game.overlay, None);
        game.update_board(end);
        assert_eq!(game.overlay, Some(Overlay::LevelCleared { level: 1 }));
    }

    #[test]
    fn the_last_whack_beats_an_escape_and_finishes_animating_before_enter() {
        let mut game = raised_game();
        game.escapes = game.config.max_escapes - 1;
        game.whacks = game.config.whacks_to_clear - 1;
        game.score = game.whacks * game.config.points_per_whack;
        click(&mut game, 2);
        click(&mut game, 2);
        let now = game.moles[0].stage_started_at;
        let mut other = new_mole(&game.config);
        other.hole_index = 1;
        other.stage = MoleStage::Sinking;
        other.stage_ends_at = now;
        other.pop_ups_left = 0;
        game.moles.push(other);
        click(&mut game, 10);
        game.handle_key_event(KeyCode::Enter.into(), Instant::now());
        game.update_board(now + SWING_FALL);
        assert_eq!(game.overlay, None);
        assert!(last_board(&game).whacker.unwrap().impact.unwrap().hit);
        let end = now + WHACKED_FRAME * WHACKED_FRAMES;
        game.update_board(end - Duration::from_millis(1));
        assert_eq!(game.overlay, None);
        assert!(matches!(
            last_board(&game).holes[0].mole_look,
            MoleLook::Whacked { .. }
        ));
        game.update_board(end);
        assert_eq!(game.overlay, Some(Overlay::LevelCleared { level: 1 }));
        assert_eq!(
            (game.score, game.escapes),
            (1500, game.config.max_escapes - 1)
        );
        click(&mut game, 2);
        press(&mut game, ' ');
        assert_eq!(game.overlay, Some(Overlay::LevelCleared { level: 1 }));
        game.handle_key_event(KeyCode::Enter.into(), Instant::now());
        assert_eq!((game.level, game.score, game.escapes), (2, 1500, 0));
    }

    #[test]
    fn both_endings_wait_for_enter_and_remember_the_difficulty() {
        for won in [false, true] {
            let mut game = waiting_game();
            game.start_game(Difficulty::Hard, Instant::now());
            game.score = 9000;
            let now = Instant::now();
            game.start_level(5, now);
            let (card, event) = if won {
                game.whacks = game.config.whacks_to_clear - 1;
                game.score += game.whacks * game.config.points_per_whack;
                game.moles[0].stage = MoleStage::Up;
                game.moles[0].height = 1.0;
                for _ in 0..3 {
                    game.whack(0, now);
                }
                (Overlay::Won { score: 12500 }, GameEvent::Won)
            } else {
                game.escapes = game.config.max_escapes - 1;
                game.moles[0].pop_ups_left = 0;
                game.moles[0].stage = MoleStage::Sinking;
                game.moles[0].stage_ends_at = now;
                (
                    Overlay::Lost {
                        level: 5,
                        score: 9000,
                    },
                    GameEvent::Lost,
                )
            };
            game.update_board(now + Duration::from_secs(1));
            game.update_board(now + Duration::from_secs(60));
            click(&mut game, 2);
            press(&mut game, ' ');
            assert_eq!(game.overlay, Some(card));
            assert_eq!(game.event_buffer.pop(), Some(event.clone()));
            assert!(!game.event_buffer.contains(&event));
            game.handle_key_event(KeyCode::Enter.into(), Instant::now());
            assert_eq!(
                game.overlay,
                Some(Overlay::Start {
                    selected: Difficulty::Hard
                })
            );
            game.handle_key_event(KeyCode::Enter.into(), Instant::now());
            finish_choosing(&mut game);
            assert_eq!((game.level, game.score, game.escapes), (1, 0, 0));
        }
    }

    #[test]
    fn board_tracks_only_finished_whacks_in_this_level() {
        let mut game = raised_game();
        click(&mut game, 2);
        game.update_board(Instant::now());
        assert_eq!(last_board(&game).whacks, 0);
        click(&mut game, 2);
        assert_eq!(last_board(&game).whacks, 1);
        game.set_num_moles(game.num_moles + 1, Instant::now());
        assert_eq!(last_board(&game).whacks, 0);
        for level in 1..=5 {
            game.start_level(level, Instant::now());
            let board = last_board(&game);
            assert_eq!(
                (board.level, board.whacks, board.whacks_to_clear),
                (level, 0, 10 + 5 * level)
            );
        }
    }

    #[test]
    fn changing_the_number_of_moles_restores_the_score_at_the_start_of_this_level() {
        let mut game = new_game();
        game.score = 1500;
        game.start_level(2, Instant::now());
        game.score += 200;
        game.escapes = 3;
        game.set_num_moles(game.num_moles + 1, Instant::now());
        assert_eq!((game.level, game.score, game.escapes), (2, 1500, 0));
    }

    #[test]
    fn nothing_happens_behind_the_start_card() {
        let mut game = waiting_game();
        let overlay = Overlay::Start {
            selected: Difficulty::Medium,
        };
        assert_eq!(game.overlay, Some(overlay));
        assert!(game.event_buffer.is_empty(), "no level has started");
        game.panel_update_buffer.clear();

        press(&mut game, ' ');
        click(&mut game, 2);
        game.update_board(Instant::now() + Duration::from_secs(60));

        // only the card itself moves
        let is_card = |message: &RenderMessage| matches!(message, RenderMessage::Card(_));
        assert!(game.panel_update_buffer.iter().all(is_card));
        assert!(game.event_buffer.is_empty());
        assert_eq!(game.moles.len(), 6);
    }

    #[test]
    fn enter_starts_the_selected_difficulty_with_fresh_moles() {
        let mut game = waiting_game();
        game.overlay = Some(Overlay::Start {
            selected: Difficulty::Hard,
        });
        game.panel_update_buffer.clear();

        game.handle_key_event(KeyCode::Enter.into(), Instant::now());
        game.panel_update_buffer.clear();
        finish_choosing(&mut game);

        assert_eq!((game.difficulty, game.level), (Difficulty::Hard, 1));
        assert_eq!(game.overlay, None);
        assert!(matches!(
            game.panel_update_buffer[0],
            RenderMessage::Overlay(None)
        ));
        assert_eq!(game.event_buffer, [GameEvent::LevelStarted { level: 1 }]);
        assert!(game.moles.iter().all(|mole| mole.height == 0.0));
    }

    #[test]
    fn a_new_level_keeps_the_score_but_not_the_escapes() {
        let mut game = new_game();
        game.score = 300;
        game.escapes = 2;

        game.start_level(2, Instant::now());

        let board = last_board(&game);
        assert_eq!((board.score, board.escapes), (300, 0));
    }

    #[test]
    fn moving_the_mouse_in_any_way_moves_the_whacker_once_per_tick() {
        for kind in [
            MouseEventKind::Moved,
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::Drag(MouseButton::Right),
        ] {
            let mut game = raised_game();
            for column in 2..12 {
                mouse(&mut game, kind, column, 4);
            }
            assert!(game.panel_update_buffer.is_empty(), "waits for the tick");

            game.update_board(Instant::now());
            game.update_board(Instant::now());

            assert_eq!(game.panel_update_buffer.len(), 1);
            let whacker = last_board(&game).whacker.unwrap();
            assert_eq!(whacker.mouse, Position::new(11, 4));
            assert!(game.event_buffer.is_empty());
        }
    }

    #[test]
    fn moving_outside_the_garden_hides_the_whacker_and_queues_nothing_more() {
        let mut game = raised_game();
        mouse(&mut game, MouseEventKind::Moved, 4, 4);
        game.update_board(Instant::now());
        mouse(&mut game, MouseEventKind::Moved, 40, 4);
        game.update_board(Instant::now());
        assert_eq!(last_board(&game).whacker, None);

        game.panel_update_buffer.clear();
        mouse(&mut game, MouseEventKind::Moved, 41, 4);
        click(&mut game, 42);
        game.update_board(Instant::now());

        assert!(game.panel_update_buffer.is_empty());
    }

    // what the last click threw up when the whacker landed
    fn landing(game: &mut Game) -> Impact {
        game.update_board(Instant::now() + SWING_FALL);
        last_board(game).whacker.unwrap().impact.unwrap()
    }

    #[test]
    fn every_click_in_the_garden_swings_whether_it_hits_or_misses() {
        let mut game = raised_game();
        click(&mut game, 2);
        assert!(landing(&mut game).hit);

        // bare ground isn't a miss by the rules, but the whacker still comes down on it
        game.event_buffer.clear();
        click(&mut game, 10);
        assert!(!landing(&mut game).hit);
        assert!(game.event_buffer.is_empty());

        let mut game = target_game();
        click(&mut game, 2);
        assert!(!landing(&mut game).hit, "nobody's home");
        assert_eq!(game.event_buffer, [GameEvent::Missed]);
    }

    #[test]
    fn a_click_is_traced_with_what_it_found_and_what_came_of_it() {
        let mut game = raised_game();
        let mut listener = Listener::new();

        for (column, expected) in [
            (2, "hole 0, Pip Up → hit, 50 HP left"),
            (2, "hole 0, Pip Up → whacked"),
            (2, "hole 0 → ignored, it's just been whacked"),
            (10, "no hole there, just a swing"),
        ] {
            click(&mut game, column);
            assert_eq!(
                listener.lines(),
                [format!("GAME Click {column},2 → {expected}")]
            );
        }

        game.whacks = game.config.whacks_to_clear;
        click(&mut game, 2);
        assert_eq!(
            listener.lines(),
            ["GAME Click 2,2 → ignored, the level's already cleared"]
        );

        let mut game = target_game();
        listener.lines();
        click(&mut game, 2);
        assert_eq!(
            listener.lines(),
            ["GAME Click 2,2 → hole 0, Pip Down → missed"]
        );
    }

    #[test]
    fn a_click_on_an_old_screen_is_traced_but_the_mouse_moving_never_is() {
        let mut game = raised_game();
        game.show_overlay(Overlay::LevelCleared { level: 1 }, Instant::now());
        let mut listener = Listener::new();

        click(&mut game, 2);
        assert_eq!(
            listener.lines(),
            ["GAME Click 2,2 → ignored, Renderer hasn't drawn this screen yet"]
        );

        for mut game in [game, raised_game(), choosing_game()] {
            listener.lines();
            mouse(&mut game, MouseEventKind::Moved, 22, 2);
            assert_eq!(listener.lines(), [""; 0]);
        }
    }

    #[test]
    fn choosing_and_starting_and_ending_a_level_are_traced_with_the_reason() {
        let mut game = choosing_game();
        let mut listener = Listener::new();
        click(&mut game, 2);
        finish_choosing(&mut game);
        assert_eq!(
            listener.lines(),
            [
                "GAME Click 2,2 → Easy chosen → level 1 once its mole is whacked",
                "GAME Level 1 started, 5 moles, 15 to whack, 3 escapes allowed",
            ]
        );

        for (level, whacks, escapes, expected) in [
            (2, 100, 0, "Level 2 cleared → show card, moles paused"),
            (5, 100, 0, "Level 5 cleared → game won, moles paused"),
            (3, 0, 3, "Level 3 lost, 3 escapes → show card, moles paused"),
        ] {
            let now = Instant::now();
            game.start_level(level, now);
            game.whacks = whacks;
            game.escapes = escapes;
            listener.lines();
            game.update_board(now);
            assert_eq!(listener.lines(), [format!("GAME {expected}")]);
        }
    }

    #[test]
    fn a_surviving_mole_winces_and_keeps_its_schedule() {
        let mut game = raised_game();
        let due = game.moles[0].stage_ends_at;

        click(&mut game, 2);
        game.update_board(Instant::now());
        assert_eq!(last_board(&game).holes[0].mole_look, MoleLook::Wincing);
        game.update_board(Instant::now() + WINCE);

        assert_eq!(last_board(&game).holes[0].mole_look, MoleLook::Injured);
        assert_eq!(game.moles[0].stage_ends_at, due);
    }

    #[test]
    fn quick_clicks_all_count_until_the_mole_is_whacked_and_then_only_swing() {
        let mut game = raised_game();
        for _ in 0..5 {
            click(&mut game, 2);
        }

        let hits = |event: &&GameEvent| matches!(event, GameEvent::MoleHit { .. });
        assert_eq!(game.event_buffer.iter().filter(hits).count(), 2);
        assert_eq!(game.event_buffer.len(), 3, "{:?}", game.event_buffer);
        assert_eq!(game.score, game.config.points_per_whack);
        assert!(!landing(&mut game).hit, "the last click hit nothing");
    }

    #[test]
    fn changing_the_number_of_moles_is_clean_in_the_middle_of_a_swing_and_a_reaction() {
        for num_moles in [7, 9] {
            let mut game = raised_game();
            click(&mut game, 2);
            click(&mut game, 2);
            game.update_board(Instant::now() + SWING_FALL);

            game.set_num_moles(num_moles, Instant::now());
            game.update_board(Instant::now());

            let board = last_board(&game);
            assert!(
                board
                    .holes
                    .iter()
                    .all(|hole| (hole.mole_height, hole.mole_look) == (0.0, MoleLook::Unhurt))
            );
            let whacker = board.whacker.unwrap();
            assert_eq!((whacker.lift, whacker.impact), (1.0, None));
        }
    }

    #[test]
    fn a_rebuilt_board_or_whacked_mole_never_shows_the_last_swing() {
        let actions: [fn(&mut Game); 3] = [
            |game| game.set_num_moles(7, Instant::now()),
            |game| game.set_num_moles(9, Instant::now()),
            |game| click(game, 2),
        ];
        for action in actions {
            // the first hit has just landed, and one more will finish the mole off
            let mut game = raised_game();
            click(&mut game, 2);
            assert!(landing(&mut game).hit);
            game.panel_update_buffer.clear();

            action(&mut game);
            game.update_board(Instant::now());

            assert_eq!(game.panel_update_buffer.len(), 1);
            assert_eq!(last_board(&game).whacker.unwrap().impact, None);
        }
    }

    #[test]
    fn every_click_during_rise_up_and_sink_damages_the_mole() {
        let mut game = target_game();
        game.config.whacker_damage = 3;
        let mut hp = game.config.mole_hp;
        for stage in [MoleStage::Rising, MoleStage::Up, MoleStage::Sinking] {
            let due = game.moles[0].stage_ends_at;
            game.update_board(due + Duration::from_millis(1));
            assert_eq!(game.moles[0].stage, stage);
            for _ in 0..2 {
                click(&mut game, 2);
                hp -= 3;
                assert_eq!(game.moles[0].hp, hp);
                assert_eq!(
                    game.event_buffer.pop(),
                    Some(GameEvent::MoleHit {
                        name: "Pip".into(),
                        damage: 3,
                        hp_left: hp,
                    })
                );
            }
        }
    }

    #[test]
    fn only_clicks_inside_a_hidden_moles_hole_miss() {
        let mut game = target_game();
        click(&mut game, 6);
        assert!(game.event_buffer.is_empty());
        click(&mut game, 2);
        assert_eq!(game.event_buffer, [GameEvent::Missed]);
    }

    #[test]
    fn whacked_mole_reacts_then_a_fresh_one_waits_underground_and_rises() {
        let mut game = target_game();
        game.moles[0].hp = 1;
        game.config.whacker_damage = 7;
        game.config.points_per_whack = 37;
        game.mole_names = vec!["Dot".into()];
        game.moles[0].stage_ends_at = Instant::now() - Duration::from_millis(10);
        game.update_board(Instant::now());
        let before = Instant::now();
        click(&mut game, 2);
        let after = Instant::now();
        click(&mut game, 2);
        assert_eq!(
            game.event_buffer,
            [
                GameEvent::MoleHit {
                    name: "Pip".into(),
                    damage: 7,
                    hp_left: 0
                },
                GameEvent::MoleWhacked { name: "Pip".into() },
            ]
        );
        let hole = &last_board(&game).holes[0];
        assert_eq!(hole.mole_look, MoleLook::Whacked { frame: 0 });
        assert_eq!(hole.mole_height, 1.0);
        assert_eq!(last_board(&game).score, 37);
        assert_eq!(last_board(&game).escapes, 0);

        // the time underground only starts once the reaction is over
        let reaction = WHACKED_FRAME * WHACKED_FRAMES;
        let (before, after) = (before + reaction, after + reaction);
        game.update_board(after);
        assert_eq!(last_board(&game).holes[0].mole_height, 0.0);
        assert_eq!(last_board(&game).holes[0].mole_look, MoleLook::Unhurt);
        click(&mut game, 2);
        assert_eq!(game.event_buffer.last(), Some(&GameEvent::Missed));
        let due = game.moles[0].stage_ends_at;
        assert!(due >= before + *game.config.mole_timings.down.start());
        assert!(due <= after + *game.config.mole_timings.down.end());
        game.update_board(due + Duration::from_millis(1));
        let mole = &game.moles[0];
        assert_eq!(mole.name, "Dot");
        assert_eq!(mole.hp, game.config.mole_hp);
        assert_eq!(mole.hole_index, 0);
        assert!(mole.height > 0.0);
        assert_eq!(game.event_buffer.len(), 3);
    }

    // give a mole stages of a second each, starting from now, with its last pop-up still to come
    fn about_to_leave(mole: &mut Mole, now: Instant) {
        let second = Duration::from_secs(1);
        mole.timings.down = second..=second;
        mole.timings.rise = second;
        mole.timings.up = second..=second;
        mole.timings.sink = second;
        mole.stage_ends_at = now + second;
        mole.pop_ups_left = 1;
    }

    #[test]
    fn a_mole_that_goes_down_for_the_last_time_escapes_and_another_moves_in() {
        let mut game = target_game();
        let now = Instant::now();
        let second = Duration::from_secs(1);
        about_to_leave(&mut game.moles[0], now);
        game.update_board(now + second * 2);
        click(&mut game, 2);
        game.event_buffer.clear();
        game.mole_names = vec!["Dot".into()];

        game.update_board(now + second * 4 - Duration::from_millis(1));
        assert_eq!(game.event_buffer, []);
        assert_eq!(game.moles[0].name, "Pip");
        let mut listener = Listener::new();
        game.update_board(now + second * 4);

        assert_eq!(
            game.event_buffer,
            [GameEvent::MoleEscaped { name: "Pip".into() }]
        );
        assert_eq!(
            listener.lines(),
            ["GAME Hole 0, Pip escaped, 2 escapes left"]
        );
        let board = last_board(&game);
        assert_eq!((board.escapes, board.whacks, board.score), (1, 0, 0));
        assert_eq!(board.holes[0].mole_height, 0.0);
        let mole = &game.moles[0];
        assert_eq!((mole.name.as_str(), mole.hole_index), ("Dot", 0));
        assert_eq!(mole.hp, game.config.mole_hp);
    }

    #[test]
    fn a_mole_with_pop_ups_left_does_not_escape() {
        let mut game = target_game();
        let now = Instant::now();
        about_to_leave(&mut game.moles[0], now);
        game.moles[0].pop_ups_left = 2;

        game.update_board(now + Duration::from_secs(5));

        assert_eq!(game.event_buffer, []);
        assert_eq!(game.moles[0].name, "Pip");
    }

    #[test]
    fn a_late_tick_counts_an_escape_once_and_the_new_mole_is_not_late() {
        let mut game = target_game();
        let now = Instant::now();
        about_to_leave(&mut game.moles[0], now);
        game.config.max_escapes = 1;
        let left_at = now + Duration::from_secs(4);

        let late = left_at + game.config.mole_timings.down.start().mul_f32(0.5);
        game.update_board(late);
        game.update_board(late);

        assert_eq!(last_board(&game).escapes, 1);
        assert_eq!(
            game.event_buffer,
            [
                GameEvent::MoleEscaped { name: "Pip".into() },
                GameEvent::Lost,
            ]
        );
        assert_eq!(game.moles[0].stage_started_at, left_at);
    }

    fn press(game: &mut Game, key: char) {
        game.handle_key_event(KeyCode::Char(key).into(), Instant::now());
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

        assert!(!game.get_mole_name().is_empty());
        assert!(!game.mole_names.is_empty());
    }

    #[test]
    fn a_new_name_is_never_one_already_on_the_board() {
        for _ in 0..50 {
            let mut game = new_game();
            game.moles[0].name = "Pip".into();
            game.moles[1].name = "Dot".into();
            game.mole_names = vec!["Pip".into(), "Dot".into(), "Not on the board".into()];

            assert_eq!(game.get_mole_name(), "Not on the board");

            // only names on the board are left, so the full list is read again
            let name = game.get_mole_name();
            assert!(game.moles.iter().all(|mole| mole.name != name));
        }
    }

    #[test]
    fn the_name_file_has_no_repeats_and_enough_names_for_every_mole() {
        let names = read_mole_names(MOLE_NAME_FILE);

        let unique: HashSet<&String> = names.iter().collect();

        assert_eq!(unique.len(), names.len());
        assert!(names.len() > MAX_MOLES as usize);
        assert!(names.iter().all(|name| !name.trim().is_empty()));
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
    fn brackets_no_longer_change_the_number_of_moles() {
        for key in ['[', ']'] {
            let mut game = new_game();
            game.panel_update_buffer.clear();

            press(&mut game, key);

            assert_eq!((game.moles.len(), game.holes.len()), (8, 8));
            assert!(game.panel_update_buffer.is_empty());
        }
    }

    #[test]
    fn changing_the_number_of_moles_gives_each_a_hole_and_a_new_name() {
        for num_moles in [7, 9] {
            let mut game = new_game();
            let names_before = game.mole_names.len();

            game.set_num_moles(num_moles, Instant::now());

            assert_eq!(game.moles.len() as u64, num_moles);
            assert_eq!(game.holes.len() as u64, num_moles);
            assert_eq!(names_before - game.mole_names.len(), game.moles.len());
            assert_each_mole_has_its_own_hole(&game);
        }
    }

    #[test]
    fn the_number_of_moles_stays_within_what_fits() {
        for (num_moles, expected) in [(0, 5), (200, 25)] {
            let mut game = new_game();

            game.set_num_moles(num_moles, Instant::now());

            assert_eq!((game.moles.len(), game.holes.len()), (expected, expected));
        }
    }

    #[test]
    fn asking_for_the_same_number_of_moles_leaves_them_alone() {
        let mut game = new_game();
        let names_before = game.mole_names.len();

        game.set_num_moles(game.num_moles, Instant::now());

        assert_eq!(game.mole_names.len(), names_before);
    }

    // the most recent board queued for the Garden panel
    fn last_board(game: &Game) -> &BoardSnapshot {
        let board = |message| match message {
            &RenderMessage::Panel(PanelUpdate {
                target: PanelKind::Game,
                op: PanelOps::Game(GamePanelOp::Replace(ref board)),
            }) => Some(board),
            _ => None,
        };
        let mut newest_first = game.panel_update_buffer.iter().rev();
        newest_first.find_map(board).expect("a board update")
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
                (2, 0),
                (4, 0),
                (1, 1),
                (3, 1),
                (0, 2),
                (2, 2),
                (4, 2)
            ]
        );
        assert!(board.holes.iter().all(|h| h.mole_height == 0.0));
    }

    #[test]
    fn every_garden_has_the_right_number_of_holes_in_centered_rows() {
        for num_holes in MIN_HOLES..=MAX_HOLES {
            let holes = init_holes(num_holes);
            assert_eq!(holes.len() as u64, num_holes);

            let last_column = holes.iter().map(|h| h.pos_x).max().unwrap();
            let spots: HashSet<_> = holes.iter().map(|h| (h.pos_x, h.pos_y)).collect();
            assert_eq!(spots.len(), holes.len(), "{num_holes} holes overlap");
            for (x, y) in &spots {
                let mirrored = (last_column - x, *y);
                assert!(spots.contains(&mirrored), "{num_holes} holes are lopsided");
            }
        }
    }

    #[test]
    fn gardens_look_the_same_from_top_and_bottom_except_the_smallest() {
        for num_holes in MIN_HOLES + 1..=MAX_HOLES {
            let holes = init_holes(num_holes);
            let last_row = holes.last().unwrap().pos_y;
            let spots: HashSet<_> = holes.iter().map(|h| (h.pos_x, h.pos_y)).collect();
            let flipped = spots.iter().map(|&(x, y)| (x, last_row - y)).collect();

            assert_eq!(spots, flipped, "{num_holes} holes");
        }
    }

    #[test]
    fn only_the_hole_whose_mole_is_rising_changes() {
        let mut game = new_game();
        let now = Instant::now();
        for mole in &mut game.moles {
            mole.stage_ends_at = now + Duration::from_secs(10);
        }
        game.moles[3].stage_ends_at = now;

        game.update_board(now);
        let halfway = now + (game.moles[3].stage_ends_at - now) / 2;
        game.update_board(halfway);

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

        game.update_board(now);

        assert!(game.panel_update_buffer.is_empty());
    }

    #[test]
    fn terminal_resize_is_passed_on_to_the_renderer() {
        let mut game = new_game();

        game.handle_event(Event::Resize(80, 24), Instant::now());

        assert!(matches!(
            game.panel_update_buffer.last(),
            Some(RenderMessage::Resize)
        ));
    }

    #[test]
    fn finds_the_mole_whose_hole_is_at_a_screen_position() {
        let mut game = new_game();
        let holes = (0..8).map(|i| Rect::new(i * 10, 0, 5, 3)).collect();
        let (_layout_tx, layout_rx) = watch::channel(BoardLayout {
            holes,
            ..BoardLayout::default()
        });
        game.layout_rx = layout_rx;

        let mole = game.mole_at((32, 1).into()).unwrap();

        assert_eq!(game.moles[mole].hole_index, 3);
        assert_eq!(game.mole_at((36, 1).into()), None, "between holes");
    }

    #[test]
    fn a_position_in_a_hole_that_was_just_removed_finds_no_mole() {
        let mut game = new_game();
        let holes = (0..8).map(|i| Rect::new(i * 10, 0, 5, 3)).collect();
        let (_layout_tx, layout_rx) = watch::channel(BoardLayout {
            holes,
            ..BoardLayout::default()
        });
        game.layout_rx = layout_rx;

        game.set_num_moles(7, Instant::now());

        assert_eq!(game.mole_at((72, 1).into()), None);
    }

    // everything a game says during its first simulated minute, if nobody whacks anything
    fn play_a_minute(started_at: Instant, seed: u64) -> String {
        let mut game = game_at(started_at, SmallRng::seed_from_u64(seed));
        game.handle_key_event(KeyCode::Enter.into(), started_at);
        for tick in 0..60_000 / GAME_TICK_DURATION_IN_MILLIS as u32 {
            let elapsed = Duration::from_millis(GAME_TICK_DURATION_IN_MILLIS) * tick;
            game.update_board(started_at + elapsed);
        }
        format!("{:?} {:?}", game.panel_update_buffer, game.event_buffer)
    }

    #[test]
    fn a_game_can_be_played_again_exactly_from_its_seed() {
        let now = Instant::now();

        assert_eq!(play_a_minute(now, 1), play_a_minute(now, 1));
        assert_ne!(play_a_minute(now, 1), play_a_minute(now, 2));
    }

    #[test]
    fn a_game_never_looks_at_the_real_clock() {
        // hours ahead of it, as a simulated game soon is
        let later = Instant::now() + Duration::from_secs(10_000);

        assert_eq!(
            play_a_minute(Instant::now(), 1),
            play_a_minute(later, 1),
            "only the time since it started matters"
        );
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
    fn changing_the_number_of_moles_resets_the_board_at_any_stage() {
        for num_moles in [7, 9] {
            for stages_passed in 1..=4 {
                let mut game = new_game();
                for mole in &mut game.moles {
                    for _ in 0..stages_passed {
                        mole.update(mole.stage_ends_at);
                    }
                    let halfway = (mole.stage_ends_at - mole.stage_started_at) / 2;
                    mole.update(mole.stage_started_at + halfway);
                }

                game.set_num_moles(num_moles, Instant::now());

                let holes = &last_board(&game).holes;
                assert_eq!(holes.len() as u64, num_moles);
                assert!(holes.iter().all(|h| h.mole_height == 0.0));
                assert_each_mole_has_its_own_hole(&game);
            }
        }
    }
}
