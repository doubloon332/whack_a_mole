// Table - where a bot sits down to play: the real game & its real drawing, on a simulated clock

use crate::game::{GAME_TICK_DURATION_IN_MILLIS, Game};
use crate::message_format::{BoardLayout, BoardSnapshot, GameEvent, Overlay, RenderMessage};
use crate::mole::Mole;
use crate::renderer::Screen;

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use rand::SeedableRng;
use rand::rngs::SmallRng;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::Position;
use tokio::sync::{mpsc, watch};

use std::iter;
use std::time::{Duration, Instant};

pub const TICK: Duration = Duration::from_millis(GAME_TICK_DURATION_IN_MILLIS);

// Everything is read back after every tick, so this only has to hold what one tick can send. That
// includes up to two events for every click made since the last one.
const CHANNEL_CAPACITY: usize = 1000;

pub struct Table {
    game: Game,
    screen: Screen,
    terminal: Terminal<TestBackend>,
    started_at: Instant,
    ticks: u32,
    render_rx: mpsc::Receiver<RenderMessage>,
    event_rx: mpsc::Receiver<GameEvent>,
    layout_tx: watch::Sender<BoardLayout>,
    shutdown_rx: watch::Receiver<bool>,
}

impl Table {
    // a new game showing its start card; the same seed & the same inputs always play out the same
    pub async fn new(seed: u64, width: u16, height: u16) -> Self {
        let (render_tx, render_rx) = mpsc::channel(CHANNEL_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(CHANNEL_CAPACITY);
        let (layout_tx, layout_rx) = watch::channel(BoardLayout::default());
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let now = Instant::now(); // only somewhere to count from
        let rng = SmallRng::seed_from_u64(seed);
        let mut game = Game::new(render_tx, event_tx, layout_rx, shutdown_tx, now, rng);
        game.init(now);
        let mut table = Self {
            game,
            screen: Screen::new(),
            terminal: Terminal::new(TestBackend::new(width, height))
                .expect("a pretend terminal always works"),
            started_at: now,
            ticks: 0,
            render_rx,
            event_rx,
            layout_tx,
            shutdown_rx,
        };
        table.tick().await;
        table
    }

    // let one tick of the game go by & draw it, returning what happened
    pub async fn tick(&mut self) -> Vec<GameEvent> {
        self.ticks += 1;
        self.game
            .tick(self.now())
            .await
            .expect("the table is still listening to its game");
        while let Ok(message) = self.render_rx.try_recv() {
            self.screen.apply(message);
        }
        if self.screen.needs_draw() {
            let layout = self
                .screen
                .draw(&mut self.terminal)
                .expect("a pretend terminal always works");
            self.layout_tx.send_replace(layout);
        }
        iter::from_fn(|| self.event_rx.try_recv().ok()).collect()
    }

    fn now(&self) -> Instant {
        self.started_at + self.elapsed()
    }

    // ---- What the player does. The game answers on the next tick. ----

    pub fn press(&mut self, key: KeyCode) {
        self.send(Event::Key(key.into()));
    }

    pub fn move_mouse(&mut self, to: Position) {
        self.mouse(MouseEventKind::Moved, to);
    }

    pub fn click(&mut self, at: Position) {
        self.mouse(MouseEventKind::Down(MouseButton::Left), at);
    }

    pub fn mouse(&mut self, kind: MouseEventKind, at: Position) {
        self.send(Event::Mouse(MouseEvent {
            kind,
            column: at.x,
            row: at.y,
            modifiers: KeyModifiers::NONE,
        }));
    }

    pub fn resize(&mut self, width: u16, height: u16) {
        self.terminal.backend_mut().resize(width, height);
        self.send(Event::Resize(width, height));
    }

    // anything else a terminal can send
    pub fn send(&mut self, event: Event) {
        self.game.handle_event(event, self.now());
    }

    // ---- What the player can see ----

    pub fn board(&self) -> &BoardSnapshot {
        self.screen.board().expect("there's always a Garden")
    }

    // the card that's up, if there is one
    pub fn overlay(&self) -> Option<Overlay> {
        self.screen.overlay()
    }

    // where everything was drawn
    pub fn layout(&self) -> watch::Ref<'_, BoardLayout> {
        self.layout_tx.borrow()
    }

    // since the table was set up
    pub fn elapsed(&self) -> Duration {
        TICK * self.ticks
    }

    pub fn has_quit(&self) -> bool {
        *self.shutdown_rx.borrow()
    }

    // ---- What only a referee can see ----

    pub fn moles(&self) -> &[Mole] {
        self.game.moles()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Difficulty;

    async fn table_at_level_one(seed: u64) -> Table {
        let mut table = Table::new(seed, 80, 24).await;
        table.press(KeyCode::Enter);
        while table.overlay().is_some() {
            table.tick().await;
        }
        table
    }

    fn middle(table: &Table, hole: usize) -> Position {
        let area = table.layout().holes[hole];
        Position::new(area.x + area.width / 2, area.y + area.height / 2)
    }

    // whack whatever is up for a while, noting everything that happens
    async fn play_for_a_minute(seed: u64) -> Vec<GameEvent> {
        let mut table = table_at_level_one(seed).await;
        let mut events = vec![];
        while table.elapsed() < Duration::from_secs(60) {
            let up = table
                .board()
                .holes
                .iter()
                .position(|h| h.mole_height == 1.0);
            if let Some(hole) = up {
                table.click(middle(&table, hole));
            }
            events.extend(table.tick().await);
        }
        events
    }

    #[tokio::test]
    async fn a_game_starts_with_the_start_card_drawn_and_enter_begins_it() {
        let mut table = Table::new(1, 80, 24).await;
        let start = Overlay::Start {
            selected: Difficulty::Medium,
        };
        assert_eq!(table.overlay(), Some(start));
        assert_eq!(table.layout().choices.len(), 3);

        table.press(KeyCode::Enter);
        let mut events = vec![];
        while table.overlay().is_some() {
            events.extend(table.tick().await);
        }

        assert_eq!(events, [GameEvent::LevelStarted { level: 1 }]);
        assert_eq!(table.layout().holes.len(), table.board().holes.len());
        assert_eq!(table.moles().len(), table.board().holes.len());
    }

    #[tokio::test]
    async fn clicking_a_mole_where_it_is_drawn_hits_it() {
        let mut table = table_at_level_one(1).await;
        let is_up = |table: &Table| {
            table
                .board()
                .holes
                .iter()
                .position(|h| h.mole_height == 1.0)
        };
        while is_up(&table).is_none() {
            table.tick().await;
        }
        let hole = is_up(&table).unwrap();
        let name = table
            .moles()
            .iter()
            .find(|mole| mole.hole_index == hole)
            .map(|mole| mole.name.clone())
            .unwrap();

        table.click(middle(&table, hole));

        assert!(matches!(
            &table.tick().await[..],
            [GameEvent::MoleHit { name: hit, .. }] if *hit == name
        ));
    }

    #[tokio::test]
    async fn the_same_seed_plays_out_the_same_and_another_does_not() {
        let events = play_for_a_minute(1).await;

        assert!(events.contains(&GameEvent::LevelCleared), "{events:?}");
        assert_eq!(events, play_for_a_minute(1).await);
        assert_ne!(events, play_for_a_minute(2).await);
    }

    #[tokio::test]
    async fn a_resized_terminal_is_drawn_again_at_its_new_size() {
        let mut table = table_at_level_one(1).await;
        let before = table.layout().garden;

        table.resize(200, 60);
        table.tick().await;

        let after = table.layout().garden;
        assert!(after.width > before.width && after.height > before.height);
    }

    #[tokio::test]
    async fn q_quits() {
        let mut table = Table::new(1, 80, 24).await;
        assert!(!table.has_quit());

        table.press(KeyCode::Char('q'));

        assert!(table.has_quit());
    }
}
