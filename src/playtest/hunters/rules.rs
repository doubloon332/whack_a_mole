use super::*;
use crate::mole::{Mole, MoleStage};
use crate::playtest::table::TICK;
use GameEvent::*;
use ratatui::buffer::Buffer;

pub(super) type Check = Result<(), (&'static str, String)>;

// Look for the rim along the bottom and a raised head at the top. A spade,
// saucepan or effect painted over a row can hide its last distinctive cell.
pub(super) fn check_cells(board: &BoardSnapshot, layout: &BoardLayout, buf: &Buffer) -> Check {
    use crate::animation::{AIMED_DIRT, AIMED_GRASS, INJURED_FUR, WHACKED_FUR, WINCING_FUR};
    use crate::game_display::{DIRT, FACE, FUR, GRASS};
    use ratatui::style::Color;
    for (i, (&area, hole)) in layout.holes.iter().zip(&board.holes).enumerate() {
        // Single-cell holes can coincide. Only the last is drawn on top.
        if area.width == 1 && layout.holes[i + 1..].contains(&area) {
            continue;
        }
        let mut rim = false;
        let mut head = false;
        for p in area.positions() {
            let cell = &buf[p];
            let ground = matches!(cell.fg, GRASS | DIRT | AIMED_DIRT | AIMED_GRASS);
            let mole = matches!(
                cell.fg,
                FUR | FACE | WINCING_FUR | INJURED_FUR | WHACKED_FUR
            ) || matches!(cell.symbol(), "M" | "●" | "^");
            if mole && hole.mole_height == 0.0 {
                return Err((
                    "Hidden moles are invisible",
                    format!("Mole in hole {i} at {p:?}"),
                ));
            }
            let covered = !ground && !mole && cell.fg != Color::Reset;
            if p.y == area.y && (mole || covered) {
                head = true;
            }
            if p.y + 1 == area.bottom() && (ground || covered || area.width == 1 && mole) {
                rim = true;
            }
        }
        if !rim || hole.mole_height == 1.0 && !head {
            return Err((
                "The hole and raised mole are visible",
                format!(
                    "Hole {i} at {area:?}, height {}, rim {rim}, head {head}",
                    hole.mole_height
                ),
            ));
        }
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Expected {
    pub enter: bool,
    pub clicks: Vec<GameEvent>,
}

#[derive(Clone)]
struct Occupant {
    name: String,
    hp: u32,
    stage: MoleStage,
    since: Duration,
    pop_ups: u32, // so far
}

impl Occupant {
    fn new(m: &Mole, config: &GameConfig, now: Duration) -> Self {
        Self {
            name: m.name.clone(),
            hp: config.mole_hp,
            stage: m.stage,
            since: now,
            pop_ups: 0,
        }
    }

    // whether it has just gone down for the last time
    fn has_left(&self, m: &Mole, config: &GameConfig) -> bool {
        self.stage == MoleStage::Sinking
            && m.stage == MoleStage::Down
            && self.pop_ups == config.pop_ups_per_mole
    }

    fn check(&mut self, m: &Mole, config: &GameConfig, now: Duration) -> Check {
        let pan = config.has_saucepans && self.hp == config.mole_hp;
        if m.hp != self.hp || m.has_saucepan != pan {
            return Err((
                "Health and saucepans follow hits",
                format!(
                    "{} expected {} HP, saucepan {pan}, got {} HP, saucepan {}",
                    m.name, self.hp, m.hp, m.has_saucepan
                ),
            ));
        }
        if self.stage != m.stage {
            self.stage = m.stage;
            self.since = now;
            self.pop_ups += u32::from(m.stage == MoleStage::Rising);
        }
        let is_leaving = self.pop_ups == config.pop_ups_per_mole;
        if m.leaving.is_some() != is_leaving {
            return Err((
                "Moles are packed for their last pop-up and no other",
                format!("{} on pop-up {}, {:?}", m.name, self.pop_ups, m.leaving),
            ));
        }
        let timings = &config.mole_timings;
        let limit = match self.stage {
            MoleStage::Down => *timings.down.end(),
            MoleStage::Rising => timings.rise,
            MoleStage::Up => *timings.up.end(),
            MoleStage::Sinking => timings.sink,
            MoleStage::Whacked => {
                crate::animation::WHACKED_FRAME * crate::animation::WHACKED_FRAMES
            }
        };
        if now - self.since > limit + TICK {
            return Err((
                "Moles move on time",
                format!(
                    "{} stayed {:?} for {:?}, limit {limit:?}",
                    m.name,
                    self.stage,
                    now - self.since
                ),
            ));
        }
        Ok(())
    }
}

// Follow the journal independently of the counters the player sees.
#[derive(Clone)]
pub(super) struct Rules {
    pub difficulty: Difficulty,
    level: u32,
    score: u32,
    escapes: u32,
    whacks: u32,
    since: Duration,
    card: Option<Overlay>,
    config: GameConfig,
    chosen: bool,
    occupants: Vec<Occupant>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            difficulty: Difficulty::default(),
            level: 0,
            score: 0,
            escapes: 0,
            whacks: 0,
            since: Duration::ZERO,
            card: Some(Overlay::Start {
                selected: Difficulty::default(),
            }),
            config: GameConfig::default(),
            chosen: false,
            occupants: vec![],
        }
    }
}

impl Rules {
    pub fn after_tick(
        &mut self,
        table: &Table,
        events: &[GameEvent],
        expected: &Expected,
        screen: Rect,
    ) -> Check {
        check_running(table)?;
        self.check(
            events,
            table.board(),
            table.overlay(),
            table.elapsed(),
            expected,
        )?;
        let layout = table.layout();
        check_board_and_layout(table.board(), table.moles(), &layout, screen)?;
        if table.overlay().is_none() {
            check_cells(table.board(), &layout, table.buffer())?;
        }
        // Count the sinks that caused a loss. After that the card freezes play,
        // just as the last whack freezes the other moles in a cleared level.
        if !self.cleared() && (table.overlay().is_none() || events.contains(&Lost)) {
            self.check_moles(table.moles(), events, table.elapsed())?;
        }
        Ok(())
    }

    pub fn expect(&mut self, table: &Table, input: Input) -> Expected {
        let enter = matches!(input, Input::Key(KeyCode::Enter) | Input::EnterAndClick(_));
        if let Some(Overlay::Start { selected }) = self.card
            && !self.chosen
        {
            let choices = Difficulty::ALL;
            let current = choices.iter().position(|d| *d == selected).unwrap();
            let choice = match input {
                Input::Key(KeyCode::Left | KeyCode::Up) => Some(current.saturating_sub(1)),
                Input::Key(KeyCode::Right | KeyCode::Down) => Some(current + 1),
                Input::Key(KeyCode::Char(n @ '1'..='3')) => Some(n as usize - '1' as usize),
                Input::Click(at, _)
                | Input::Mouse(MouseEventKind::Moved | MouseEventKind::Drag(_), at) => table
                    .layout()
                    .choices
                    .iter()
                    .position(|area| area.contains(at)),
                _ => None,
            };
            self.chosen = enter || (choice.is_some() && matches!(input, Input::Click(..)));
            if let Some(&selected) = choice.and_then(|i| choices.get(i)) {
                self.card = Some(Overlay::Start { selected });
            }
        }
        let clicks = match input {
            Input::Click(at, count) if self.card.is_none() => {
                self.expected_clicks(table, at, count)
            }
            _ => vec![],
        };
        Expected { enter, clicks }
    }

    pub fn check_moles(&mut self, moles: &[Mole], events: &[GameEvent], now: Duration) -> Check {
        if self.occupants.is_empty() {
            self.occupants = moles
                .iter()
                .map(|m| Occupant::new(m, &self.config, now))
                .collect();
        }
        let mut escapes = events.iter().filter_map(|event| match event {
            MoleEscaped { name } => Some(name),
            _ => None,
        });
        // The journal reports escapes in the same order as the game's mole list.
        for (old, m) in self.occupants.iter_mut().zip(moles) {
            let has_escaped = old.hp > 0 && old.has_left(m, &self.config);
            if has_escaped {
                let reported = escapes.next();
                if reported != Some(&old.name) {
                    return Err((
                        "A mole escapes once, after its last pop-up",
                        format!("Expected {}, reported {reported:?}", old.name),
                    ));
                }
            }
            let is_replaced = has_escaped || old.hp == 0;
            if is_replaced == (old.name == m.name) {
                return Err((
                    "Only whacked and escaped moles get replaced",
                    format!("{} became {}", old.name, m.name),
                ));
            }
            if is_replaced {
                *old = Occupant::new(m, &self.config, now);
            }
            old.check(m, &self.config, now)?;
        }
        if let Some(name) = escapes.next() {
            return Err((
                "A mole escapes once, after its last pop-up",
                format!("Unexpected escape by {name}"),
            ));
        }
        Ok(())
    }

    pub fn check(
        &mut self,
        events: &[GameEvent],
        board: &BoardSnapshot,
        card: Option<Overlay>,
        now: Duration,
        expected: &Expected,
    ) -> Check {
        let enter = expected.enter;
        let expected = &expected.clicks;
        let clicks = events
            .iter()
            .filter(|e| matches!(e, MoleHit { .. } | MoleWhacked { .. } | Missed));
        if !clicks.eq(expected.iter()) {
            return Err((
                "Clicks match the mole under the pointer",
                format!("Expected {expected:?}, got {events:?}"),
            ));
        }
        let before = self.card;
        for event in events {
            self.record(event, enter)?;
        }
        self.check_card(before, card, now, enter, events)?;
        self.check_board(board)
    }

    fn record(&mut self, event: &GameEvent, enter: bool) -> Check {
        match (self.card, event) {
            (Some(Overlay::Start { selected }), LevelStarted { level: 1 }) => {
                self.score = 0;
                self.start(selected, 1);
            }
            (Some(Overlay::LevelCleared { level }), LevelStarted { level: next })
                if enter && *next == level + 1 =>
            {
                self.start(self.difficulty, *next);
            }
            (None, MoleHit { name, .. }) => {
                if let Some(m) = self.occupants.iter_mut().find(|m| m.name == *name) {
                    m.hp = m.hp.saturating_sub(self.config.whacker_damage);
                }
            }
            (None, Missed) => {}
            (None, MoleWhacked { .. }) => {
                self.whacks += 1;
                self.score += self.config.points_per_whack;
            }
            (None, MoleEscaped { .. }) if self.whacks < self.config.whacks_to_clear => {
                self.escapes += 1
            }
            (None, Lost) if self.escapes >= self.config.max_escapes => {
                self.card = Some(Overlay::Lost {
                    score: self.score,
                    level: self.level,
                });
            }
            (None, LevelCleared) if self.cleared() && self.level < NUM_LEVELS => {
                self.card = Some(Overlay::LevelCleared { level: self.level });
            }
            (None, Won) if self.cleared() && self.level == NUM_LEVELS => {
                self.card = Some(Overlay::Won { score: self.score });
            }
            _ => {
                return Err((
                    "Levels start and end in order for the right reason",
                    format!(
                        "Unexpected {event:?} at level {} with {} whacks and {} escapes",
                        self.level, self.whacks, self.escapes
                    ),
                ));
            }
        }
        Ok(())
    }

    fn check_card(
        &mut self,
        before: Option<Overlay>,
        card: Option<Overlay>,
        now: Duration,
        enter: bool,
        events: &[GameEvent],
    ) -> Check {
        if enter && matches!(before, Some(Overlay::Won { .. } | Overlay::Lost { .. })) {
            self.chosen = false;
            self.card = Some(Overlay::Start {
                selected: self.difficulty,
            });
        }
        if card.is_none() && self.escapes >= self.config.max_escapes {
            return Err((
                "The escape limit ends the game",
                format!(
                    "Expected a loss at {} escapes, still playing at {}",
                    self.config.max_escapes, self.escapes
                ),
            ));
        }
        if self.card != card {
            return Err((
                "Cards agree with level events",
                format!("Expected {:?}, saw {card:?} after {events:?}", self.card),
            ));
        }
        if !crate::message_format::is_same_card(before, card) {
            self.since = now;
        }
        let limit = if card.is_some() {
            CARD_LIMIT
        } else {
            LEVEL_LIMIT
        };
        if now - self.since > limit {
            return Err((
                "Levels and cards finish in time",
                format!("Level {}, card {card:?} after {limit:?}", self.level),
            ));
        }
        Ok(())
    }

    fn check_board(&self, board: &BoardSnapshot) -> Check {
        if board.score != self.score || board.whacks != self.whacks {
            return Err((
                "Each whack scores exactly once",
                format!(
                    "Expected {} points and {} whacks, saw {} and {}",
                    self.score, self.whacks, board.score, board.whacks
                ),
            ));
        }
        if board.escapes != self.escapes {
            return Err((
                "Escapes match the journal",
                format!("Expected {}, saw {}", self.escapes, board.escapes),
            ));
        }
        if self.level != 0
            && (board.level != self.level
                || board.max_escapes != self.config.max_escapes
                || board.points_per_whack != self.config.points_per_whack
                || board.whacks_to_clear != self.config.whacks_to_clear
                || board.holes.len() != self.config.num_moles as usize)
        {
            return Err((
                "Board matches the level settings",
                format!(
                    "Expected {:?} level {}, saw level {} with {} holes, escape limit {}, whack goal {}, points {}",
                    self.difficulty,
                    self.level,
                    board.level,
                    board.holes.len(),
                    board.max_escapes,
                    board.whacks_to_clear,
                    board.points_per_whack
                ),
            ));
        }
        Ok(())
    }

    pub fn start(&mut self, difficulty: Difficulty, level: u32) {
        self.occupants.clear();
        self.difficulty = difficulty;
        self.config = GameConfig::for_level(difficulty, level);
        self.level = level;
        self.whacks = 0;
        self.escapes = 0;
        self.card = None;
    }

    fn cleared(&self) -> bool {
        self.whacks == self.config.whacks_to_clear && self.escapes < self.config.max_escapes
    }

    // A burst lands on the same drawing, even if the first click knocks off a saucepan.
    fn expected_clicks(&self, table: &Table, at: Position, count: usize) -> Vec<GameEvent> {
        let config = &self.config;
        let mut expected = vec![];
        let layout = table.layout();
        if table.overlay().is_some()
            || table.board().whacks >= config.whacks_to_clear
            || !layout.garden.contains(at)
        {
            return expected;
        }
        // Check hit testing independently, in reverse paint order.
        let hole = layout
            .saucepans
            .iter()
            .rev()
            .find(|(_, base)| base.contains(at))
            .map(|(i, _)| *i)
            .or_else(|| layout.holes.iter().rposition(|r| r.contains(at)));
        let Some(mole) = table.moles().iter().find(|m| Some(m.hole_index) == hole) else {
            return expected;
        };
        let drawn = &table.board().holes[mole.hole_index];
        if matches!(drawn.mole_look, MoleLook::Whacked { .. }) {
            return expected;
        }
        if drawn.mole_height == 0.0 {
            return vec![Missed; count];
        }
        let damage = config.whacker_damage;
        let mut hp_left = self
            .occupants
            .iter()
            .find(|m| m.name == mole.name)
            .map_or(config.mole_hp, |m| m.hp);
        for _ in 0..count {
            hp_left = hp_left.saturating_sub(damage);
            expected.push(MoleHit {
                name: mole.name.clone(),
                damage,
                hp_left,
            });
            if hp_left == 0 {
                expected.push(MoleWhacked {
                    name: mole.name.clone(),
                });
                break;
            }
        }
        expected
    }
}

pub(super) fn check_running(table: &Table) -> Check {
    if table.has_quit() {
        return Err((
            "Only the quit key stops the game",
            format!("Unexpected shutdown at {:?}", table.elapsed()),
        ));
    }
    Ok(())
}

pub(super) fn check_board_and_layout(
    board: &BoardSnapshot,
    moles: &[Mole],
    layout: &BoardLayout,
    screen: Rect,
) -> Check {
    if board.holes.len() != moles.len()
        || (!layout.garden.is_empty() && layout.holes.len() != moles.len())
    {
        return Err((
            "Layout matches the board",
            format!(
                "{} moles, {} holes, {} drawn",
                moles.len(),
                board.holes.len(),
                layout.holes.len(),
            ),
        ));
    }
    for (i, m) in moles.iter().enumerate() {
        if m.name.is_empty()
            || moles[..i]
                .iter()
                .any(|other| other.name == m.name || other.hole_index == m.hole_index)
            || m.hole_index >= board.holes.len()
        {
            return Err((
                "Every mole has its own name and hole",
                format!("Invalid or repeated {} or hole {}", m.name, m.hole_index),
            ));
        }
        let h = &board.holes[m.hole_index];
        // Hidden moles can change expression without triggering a redraw.
        if h.mole_height != m.height
            || (m.height > 0.0 && h.mole_look != m.look)
            || h.flying_saucepan != m.flying_saucepan
            || h.leaving != m.leaving
        {
            return Err((
                "The board shows the right mole",
                format!(
                    "{} at hole {} is {:?} at height {} with flight {:?}, drew {h:?}",
                    m.name, m.hole_index, m.look, m.height, m.flying_saucepan
                ),
            ));
        }
    }
    for (index, _) in &layout.saucepans {
        if !board
            .holes
            .get(*index)
            .is_some_and(|h| h.mole_look == MoleLook::InSaucepan && h.mole_height > 0.0)
        {
            return Err((
                "A saucepan belongs to a visible mole",
                format!("Stray saucepan over hole {index}"),
            ));
        }
    }
    let areas = std::iter::once(&layout.garden)
        .chain(&layout.holes)
        .chain(&layout.choices)
        .chain(layout.saucepans.iter().map(|(_, area)| area));
    for area in areas {
        if !area.is_empty() && (area.right() > screen.width || area.bottom() > screen.height) {
            return Err((
                "Everything drawn fits the terminal",
                format!("{area:?} outside {screen:?}"),
            ));
        }
    }
    Ok(())
}
