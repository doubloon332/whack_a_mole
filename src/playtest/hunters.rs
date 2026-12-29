// Bug hunters play the real game and check it after every tick.
mod rules;
#[cfg(test)]
mod tests;

use super::report::{BrokenRule, Finding};
use super::table::Table;
use crate::config::{Difficulty, GameConfig, NUM_LEVELS};
use crate::message_format::{BoardLayout, BoardSnapshot, GameEvent, MoleLook, Overlay};
use crossterm::event::KeyCode;
use futures_util::FutureExt;
use rand::{RngExt, SeedableRng, rngs::SmallRng};
use ratatui::layout::{Position, Rect};
use std::{collections::VecDeque, panic::AssertUnwindSafe, time::Duration};
use tokio::{sync::mpsc, task::JoinSet};

// About twenty seconds with eight games running at once.
const GAMES: u64 = 416;
const AIM_CHANCES: [f64; 4] = [0.0, 0.03, 0.25, 0.8];
const RESIZE_CHANCES: [f64; 4] = [0.0, 0.0, 0.005, 0.04];
const RESTART_CHANCE: f64 = 0.12;
const ENTER_CHANCE: f64 = 0.2;
const KEY_CHANCE: f64 = 0.04;
const RANDOM_MOUSE_CHANCE: f64 = 0.12;
const MOVE_CHANCE: f64 = 0.25;
const BURST_CHANCE: f64 = 0.2;
const PAN_CHANCE: f64 = 0.5;
const LARGE: (u16, u16) = (320, 120);
const LEVEL_LIMIT: Duration = Duration::from_secs(180);
const CARD_LIMIT: Duration = Duration::from_secs(5);

const COMMON: &[(u16, u16)] = &[(80, 24), (80, 24), (100, 30), (120, 40), (132, 43)];
const KEYS: &[KeyCode] = &[
    KeyCode::Left,
    KeyCode::Right,
    KeyCode::Up,
    KeyCode::Down,
    KeyCode::Char('1'),
    KeyCode::Char('2'),
    KeyCode::Char('3'),
    KeyCode::Enter,
    KeyCode::Esc,
    KeyCode::Char(' '),
];
const HISTORY: usize = 8;

pub async fn run(tx: mpsc::Sender<Finding>) {
    let limit = std::thread::available_parallelism().map_or(1, usize::from);
    let mut games = JoinSet::new();
    for seed in 0..GAMES {
        if games.len() == limit {
            games.join_next().await.unwrap().unwrap();
        }
        let tx = tx.clone();
        games.spawn(async move {
            let result = guarded(seed, play(seed, &mut Story::default())).await;
            let _ = tx.send(result).await;
        });
    }
    games.join_all().await;
}

async fn guarded(seed: u64, game: impl Future<Output = rules::Check>) -> Finding {
    let (rule, detail) = match AssertUnwindSafe(game).catch_unwind().await {
        Ok(Ok(())) => return Finding::Hunt,
        Ok(Err(problem)) => problem,
        Err(payload) => {
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("unknown panic");
            ("The game never panics", message.to_owned())
        }
    };
    Finding::BrokenRule(BrokenRule { seed, rule, detail })
}

#[derive(Default)]
struct Story {
    lines: Vec<String>,
    recent: VecDeque<String>,
    sizes: Vec<(u16, u16)>,
    current: (u16, u16),
    now: Duration,
}

impl Story {
    fn remember(&mut self, action: impl std::fmt::Display) {
        if self.recent.len() == HISTORY {
            self.recent.pop_front();
        }
        self.recent
            .push_back(format!("{:.3}s  {action}", self.now.as_secs_f32()));
    }
    fn resize(&mut self, w: u16, h: u16) {
        self.current = (w, h);
        if !self.sizes.contains(&(w, h)) {
            self.sizes.push((w, h));
        }
        self.remember(format_args!("Terminal {w}x{h}"));
    }
}

pub async fn replay(seed: u64) -> String {
    let mut story = Story::default();
    let result = guarded(seed, play(seed, &mut story)).await;
    let mut sizes = story
        .sizes
        .iter()
        .take(6)
        .map(|(w, h)| format!("{w}x{h}"))
        .collect::<Vec<_>>();
    if story.sizes.len() > sizes.len() {
        sizes.push(format!("and {} more", story.sizes.len() - sizes.len()));
    }
    let mut lines = vec![format!(
        "Seed {seed} · Terminal sizes: {}",
        sizes.join(", ")
    )];
    lines.extend(story.lines);
    if let Finding::BrokenRule(b) = result {
        let (w, h) = story.current;
        lines.push(format!("Just before the failure at {w}x{h}:"));
        lines.extend(story.recent);
        lines.push(format!(
            "{:.3}s  {}. {}",
            story.now.as_secs_f32(),
            b.rule,
            b.detail
        ));
    } else {
        lines.push("No broken rules.".into());
    }
    lines.join("\n")
}

fn middle(area: Rect) -> Position {
    Position::new(area.x + area.width / 2, area.y + area.height / 2)
}

fn size(rng: &mut SmallRng) -> (u16, u16) {
    match rng.random_range(0..10) {
        0 => (1, 1),
        1..=3 => (rng.random_range(1..80), rng.random_range(1..24)),
        4 => LARGE,
        _ => COMMON[rng.random_range(0..COMMON.len())],
    }
}

fn aim(table: &Table, rng: &mut SmallRng) -> Option<Position> {
    let layout = table.layout();
    if let Some(Overlay::Start { .. }) = table.overlay() {
        return (!layout.choices.is_empty())
            .then(|| middle(layout.choices[rng.random_range(0..layout.choices.len())]));
    }
    if !layout.saucepans.is_empty() && rng.random_bool(PAN_CHANCE) {
        return Some(middle(
            layout.saucepans[rng.random_range(0..layout.saucepans.len())].1,
        ));
    }
    let holes = &table.board().holes;
    let start = rng.random_range(0..holes.len());
    (0..holes.len())
        .map(|n| (n + start) % holes.len())
        .find(|&i| {
            holes[i].mole_height > 0.0 && !matches!(holes[i].mole_look, MoleLook::Whacked { .. })
        })
        .and_then(|i| layout.holes.get(i).copied().map(middle))
}

enum Input {
    Resize(u16, u16),
    Key(KeyCode),
    Move(Position),
    Click(Position, usize),
    Wait,
}

fn input(
    table: &Table,
    rng: &mut SmallRng,
    screen: Rect,
    aim_chance: f64,
    resize_chance: f64,
) -> Input {
    // Keep unusually large draws brief so a single seed can't dominate the hunt.
    if (screen.width, screen.height) == LARGE || rng.random_bool(resize_chance) {
        let (w, h) = size(rng);
        return Input::Resize(w, h);
    }
    if table.overlay().is_some() && rng.random_bool(ENTER_CHANCE) {
        return Input::Key(KeyCode::Enter);
    }
    if rng.random_bool(KEY_CHANCE) {
        return Input::Key(KEYS[rng.random_range(0..KEYS.len())]);
    }
    let target = if rng.random_bool(aim_chance) {
        aim(table, rng)
    } else {
        None
    };
    if target.is_none() && !rng.random_bool(RANDOM_MOUSE_CHANCE) {
        return Input::Wait;
    }
    let at = target.unwrap_or_else(|| {
        Position::new(
            rng.random_range(0..screen.width),
            rng.random_range(0..screen.height),
        )
    });
    if rng.random_bool(MOVE_CHANCE) {
        Input::Move(at)
    } else if rng.random_bool(BURST_CHANCE) {
        Input::Click(at, rng.random_range(2..=5))
    } else {
        Input::Click(at, 1)
    }
}

fn check_running(table: &Table) -> rules::Check {
    if table.has_quit() {
        return Err((
            "Only the quit key stops the game",
            format!("Unexpected shutdown at {:?}", table.elapsed()),
        ));
    }
    Ok(())
}

async fn play(seed: u64, story: &mut Story) -> rules::Check {
    let mut rng = SmallRng::seed_from_u64(seed);
    let mut games = if rng.random_bool(RESTART_CHANCE) {
        2
    } else {
        1
    };
    let aim_chance = AIM_CHANCES[rng.random_range(0..AIM_CHANCES.len())];
    let resize_chance = RESIZE_CHANCES[rng.random_range(0..RESIZE_CHANCES.len())];
    let (w, h) = COMMON[rng.random_range(0..COMMON.len())];
    let mut screen = Rect::new(0, 0, w, h);
    story.resize(w, h);
    let mut table = Table::new(seed, w, h).await;
    let mut rules = rules::Rules::default();
    let mut events = vec![];
    let mut enter = false;
    let mut expected = vec![];
    loop {
        story.now = table.elapsed();
        check_running(&table)?;
        let card = table.overlay();
        let board = table.board();
        for event in &events {
            story.remember(format_args!("{event:?}"));
        }
        rules.check(&events, board, card, story.now, enter, &expected)?;
        rules::check_draw(board, table.moles(), &table.layout(), card, screen)?;
        for event in &events {
            match event {
                GameEvent::LevelStarted { level } => story
                    .lines
                    .push(format!("Level {level} on {}", rules.difficulty.name())),
                GameEvent::LevelCleared | GameEvent::Won | GameEvent::Lost => {
                    let result = match event {
                        GameEvent::Won => "Won",
                        GameEvent::Lost => "Lost",
                        _ => "Cleared",
                    };
                    let noun = if board.escapes == 1 {
                        "escape"
                    } else {
                        "escapes"
                    };
                    story.lines.push(format!(
                        "  {result} with {} points and {} {noun}",
                        board.score, board.escapes
                    ));
                    if !matches!(event, GameEvent::LevelCleared) {
                        games -= 1;
                        if games == 0 {
                            return Ok(());
                        }
                    }
                }
                _ => {}
            }
        }

        expected.clear();
        enter = false;
        match input(&table, &mut rng, screen, aim_chance, resize_chance) {
            Input::Resize(w, h) => {
                screen = Rect::new(0, 0, w, h);
                story.resize(w, h);
                table.resize(w, h);
            }
            Input::Key(key) => {
                enter = key == KeyCode::Enter;
                story.remember(format_args!("Key {key:?}"));
                table.press(key);
            }
            Input::Move(at) => {
                story.remember(format_args!("Move to {},{}", at.x, at.y));
                table.move_mouse(at);
            }
            Input::Click(at, count) => {
                story.remember(format_args!("Click {},{} ×{count}", at.x, at.y));
                expected = rules::expected_clicks(&table, at, count, &rules.config);
                for _ in 0..count {
                    table.click(at);
                }
            }
            Input::Wait => {}
        }
        events = table.tick().await;
    }
}
