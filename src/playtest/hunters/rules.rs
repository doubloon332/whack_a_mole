use super::*;
use crate::mole::Mole;
use GameEvent::*;

pub(super) type Check = Result<(), (&'static str, String)>;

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
    pub config: GameConfig,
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
        }
    }
}

impl Rules {
    pub fn check(
        &mut self,
        events: &[GameEvent],
        board: &BoardSnapshot,
        card: Option<Overlay>,
        now: Duration,
        enter: bool,
        expected: &[GameEvent],
    ) -> Check {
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
            (None, MoleHit { .. } | Missed) => {}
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
            self.card = Some(Overlay::Start {
                selected: self.difficulty,
            });
        }
        if let (Some(Overlay::Start { .. }), Some(Overlay::Start { .. })) = (self.card, card) {
            self.card = card;
        }
        if self.card != card || (card.is_none() && self.escapes >= self.config.max_escapes) {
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

    fn start(&mut self, difficulty: Difficulty, level: u32) {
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
}

// A burst lands on the same drawing, even if the first click knocks off a saucepan.
pub(super) fn expected_clicks(
    table: &Table,
    at: Position,
    count: usize,
    config: &GameConfig,
) -> Vec<GameEvent> {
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
    let mut hp_left = mole.hp;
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

pub(super) fn check_draw(
    board: &BoardSnapshot,
    moles: &[Mole],
    layout: &BoardLayout,
    card: Option<Overlay>,
    screen: Rect,
) -> Check {
    if board.holes.len() != moles.len()
        || (!layout.garden.is_empty() && layout.holes.len() != moles.len())
        || layout.overlay != card
    {
        return Err((
            "Layout matches the board",
            format!(
                "{} moles, {} holes, {} drawn, cards {card:?} and {:?}",
                moles.len(),
                board.holes.len(),
                layout.holes.len(),
                layout.overlay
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
