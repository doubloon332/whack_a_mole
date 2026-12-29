// Table - where a bot sits down to play: the real game & its real drawing, on a simulated clock

use crate::game::{GAME_TICK_DURATION_IN_MILLIS, Game};
use crate::message_format::{
    BoardLayout, BoardSnapshot, GameEvent, MoleLook, Overlay, RenderMessage,
};
use crate::mole::Mole;
use crate::renderer::Screen;

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use rand::SeedableRng;
use rand::rngs::SmallRng;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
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
    skips_pictures: bool,
    // what saucepans() was when last drawn, or None to draw again whatever happens
    drawn_saucepans: Option<Vec<(usize, u16)>>,
}

// how many lines of a mole can be seen, going by where its hole was drawn; a line shows once it's half
// way out, and all but the smallest holes have a mound in front that takes up one more
pub fn lines_showing(mole_height: f32, hole: Rect) -> u16 {
    let has_front = hole.height > 2;
    let lines = hole.height - u16::from(has_front);
    (mole_height * f32::from(lines)).round() as u16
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
            skips_pictures: false,
            drawn_saucepans: None,
        };
        table.tick().await;
        table
    }

    // Most of the time a game takes is spent drawing. For a player who only needs to know where things
    // are, this skips every picture that would leave them where they were.
    pub fn skipping_pictures(mut self) -> Self {
        self.skips_pictures = true;
        self
    }

    // whether there's been a card up, which also covers new levels, or a saucepan has moved
    fn layout_is_out_of_date(&self) -> bool {
        let has_card = self.overlay().is_some() || self.layout().overlay.is_some();
        has_card || self.drawn_saucepans != Some(self.saucepans())
    }

    // the holes with one & how much of its mole would show, going by where the holes were last drawn
    fn saucepans(&self) -> Vec<(usize, u16)> {
        let layout = self.layout();
        let holes = self.board().holes.iter().zip(&layout.holes);
        holes
            .enumerate()
            .filter(|(_, (hole, _))| hole.mole_look == MoleLook::InSaucepan)
            .map(|(i, (hole, &area))| (i, lines_showing(hole.mole_height, area)))
            .collect()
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
        if self.screen.needs_draw() && (!self.skips_pictures || self.layout_is_out_of_date()) {
            let layout = self
                .screen
                .draw(&mut self.terminal)
                .expect("a pretend terminal always works");
            self.layout_tx.send_replace(layout);
            // only now, as the holes may have changed size
            self.drawn_saucepans = Some(self.saucepans());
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
        self.drawn_saucepans = None;
        self.send(Event::Resize(width, height));
    }

    // anything else a terminal can send
    pub fn send(&mut self, event: Event) {
        self.game.handle_event(event, self.now());
    }

    // ---- What the player can see ----

    // the last picture drawn, which is out of date if pictures are being skipped
    pub fn buffer(&self) -> &Buffer {
        self.terminal.backend().buffer()
    }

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
    use crate::game::init_holes;
    use crate::game_display::GameDisplay;
    use crate::message_format::HoleSnapshot;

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

    #[test]
    fn counts_the_lines_of_a_mole_that_are_really_drawn_at_every_size() {
        for (width, height) in [
            (3, 1),
            (5, 2),
            (8, 2),
            (46, 14),
            (70, 25),
            (94, 32),
            (118, 39),
        ] {
            for num_holes in [1, 8, 15, 25] {
                let garden = Rect::new(0, 0, width, height);
                let draw = |mole_height| {
                    let holes = init_holes(num_holes).into_iter().map(|hole| HoleSnapshot {
                        pos_x: hole.pos_x,
                        pos_y: hole.pos_y,
                        mole_height,
                        ..HoleSnapshot::default()
                    });
                    let board = BoardSnapshot {
                        holes: holes.collect(),
                        ..BoardSnapshot::default()
                    };
                    let mut buf = Buffer::empty(garden);
                    let layout = GameDisplay::new().draw(&mut buf, garden, &board);
                    (buf, layout.holes[0])
                };
                let mut last = draw(0.0);
                for step in 1..=100 {
                    let heights = [step - 1, step].map(|step| step as f32 / 100.0);
                    let next = draw(heights[1]);
                    let [before, after] = heights.map(|height| lines_showing(height, next.1));
                    let context = format!("{num_holes} holes on {garden}, {heights:?}");
                    assert_eq!(before != after, last.0 != next.0, "{context}");
                    last = next;
                }
            }
        }
    }

    // moles on Hard have saucepans, which are the only part of the layout that moves
    #[tokio::test]
    async fn skipping_pictures_changes_nothing_a_player_can_tell() {
        let mut tables = [
            Table::new(1, 80, 24).await,
            Table::new(1, 80, 24).await.skipping_pictures(),
        ];
        for tick in 0..2000 {
            // swapping back & forth quickly enough to catch saucepans at every height
            let new_size = match tick {
                600..1400 if tick % 6 == 0 => Some((110, 34)),
                600..1400 if tick % 6 == 3 => Some((80, 24)),
                1400 => Some((160, 50)),
                _ => None,
            };
            let mut seen = vec![];
            for table in &mut tables {
                if let Some((width, height)) = new_size {
                    table.resize(width, height);
                }
                match tick {
                    10 => table.press(KeyCode::Char('3')),
                    20 => table.press(KeyCode::Enter),
                    _ if tick % 15 == 0 && table.overlay().is_none() => {
                        let is_up = |hole: &HoleSnapshot| hole.mole_height > 0.5;
                        let up = table.board().holes.iter().position(is_up);
                        table.click(middle(table, up.unwrap_or(0)));
                    }
                    _ => {}
                }
                let events = table.tick().await;
                seen.push((events, table.layout().clone(), table.overlay()));
            }
            assert_eq!(seen[0], seen[1], "tick {tick}");
        }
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
