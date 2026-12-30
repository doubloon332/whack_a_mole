// Person - somebody sitting at a Table, with eyes, a mind & a hand that all take time

use super::Traits;
use crate::config::{Difficulty, GameConfig};
use crate::message_format::{MoleLook, Overlay};
use crate::playtest::table::{Table, lines_showing};

use crossterm::event::KeyCode;
use rand::RngExt;
use rand::rngs::SmallRng;
use ratatui::layout::{Position, Rect};

use std::collections::VecDeque;
use std::f64::consts::TAU;
use std::time::Duration;

// ---- What everybody has in common ----

// Nobody can react faster than this, in milliseconds; sprinters who do are ruled to have guessed.
const FASTEST_REACTION_MS: f64 = 100.0;
// How much people's timing varies from one time to the next, where 0.2 is about 20% either way. Like
// real reaction times, it's now and then much slower than usual but never much faster.
const TIMING_SPREAD: f64 = 0.2;
// The same from one game to the next, as everyone has good & bad ones. Raise it to make win rates less
// all or nothing. This is a guess.
const FORM_SPREAD: f64 = 0.08;
// Fitts's law: how long even the shortest movement of the hand takes, in milliseconds.
const MOVE_START_MS: f64 = 100.0;
// How far from the middle clicks land, as a part of the size of the target. Fitts's law describes
// people who miss about 4% of the time, which makes it a little under a quarter.
const AIM_SPREAD: f64 = 0.2;
// A hand is never perfectly still, which is what makes small targets easier to miss. In columns.
const TREMOR: f64 = 0.8;

// a place on screen, measured in columns both ways, as cells are about twice as tall as they're wide
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}

impl Point {
    fn middle_of(area: Rect) -> Self {
        Self {
            x: f64::from(area.x) + f64::from(area.width) / 2.0,
            y: 2.0 * f64::from(area.y) + f64::from(area.height),
        }
    }

    fn distance_to(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    // part of the way to another point, setting off & stopping smoothly as a hand does
    fn towards(self, other: Self, progress: f64) -> Self {
        let progress = progress * progress * (3.0 - 2.0 * progress);
        Self {
            x: self.x + (other.x - self.x) * progress,
            y: self.y + (other.y - self.y) * progress,
        }
    }

    fn cell(self) -> Position {
        Position::new(self.x as u16, (self.y / 2.0) as u16)
    }
}

// a mole somebody knows about
#[derive(Debug, Clone)]
struct KnownMole {
    seen_at: Duration, // when they noticed it
    hits_left: u32, // as far as they know, counting every click as a hit until they see otherwise
    is_leaving: bool, // it has its suitcase, so it'll escape if it isn't whacked this time
}

// something that happened at a hole, which takes a moment to sink in
#[derive(Debug, Clone)]
struct Sight {
    shown_at: Duration,
    noticed_at: Duration,
    kind: SightKind,
}

#[derive(Debug, Clone, Copy)]
enum SightKind {
    Mole { look: MoleLook, is_leaving: bool }, // it came up or looks different
    Nothing,                                   // it's gone or been whacked
    Landing { hit: bool },
}

// one hole: what's on screen, and what they've made of it so far
#[derive(Debug, Clone, Default)]
struct Spot {
    on_screen: Option<MoleLook>, // unless there's nothing to whack
    unnoticed: VecDeque<Sight>,  // oldest first
    mole: Option<KnownMole>,
    clicked_at: Duration,
}

#[derive(Debug)]
struct Movement {
    hole: usize,
    from: Point,
    to: Point,
    started_at: Duration,
    ends_at: Duration,
}

// a click they haven't seen land yet
#[derive(Debug)]
struct Swing {
    aimed_at: usize,
    over: Option<usize>, // the hole it's really coming down on
}

#[derive(Debug)]
pub struct Person {
    traits: Traits,
    difficulty: Difficulty,
    rng: SmallRng,
    form: f64,          // how slow they are today, where 1.0 is usual for them
    config: GameConfig, // anyone who's played a few games knows how tough moles are & how long they stay
    spots: Vec<Spot>,   // in the same order as the holes, or empty between levels
    hand: Point,
    movement: Option<Movement>,
    over_mole: Option<usize>, // the hole they believe the mouse is already in the right place for
    swing: Option<Swing>,
    waiting_for: Option<usize>, // the hole where they want to see what their last click did
    can_click_at: Duration,
    next_lapse_at: Duration,
    distracted_until: Duration,
    press_key_at: Option<Duration>, // once they've had enough of the card that's up
}

impl Person {
    pub fn new(traits: Traits, difficulty: Difficulty, rng: SmallRng) -> Self {
        let mut person = Self {
            traits,
            difficulty,
            rng,
            form: 1.0,
            config: GameConfig::for_level(difficulty, 1),
            spots: vec![],
            hand: Point::default(),
            movement: None,
            over_mole: None,
            swing: None,
            waiting_for: None,
            can_click_at: Duration::ZERO,
            next_lapse_at: Duration::ZERO,
            distracted_until: Duration::ZERO,
            press_key_at: None,
        };
        person.form = person.around_one(FORM_SPREAD);
        person
    }

    // look at the screen, then do whatever they're ready to do before the next tick
    pub fn play(&mut self, table: &mut Table) {
        if let Some(card) = table.overlay() {
            self.read_card(card, table);
            return;
        }
        self.press_key_at = None;

        let now = table.elapsed();
        if self.spots.is_empty() {
            self.start_level(table);
        }
        if now >= self.next_lapse_at {
            self.lose_focus(now);
        }
        self.look(table);
        self.notice(now);
        // a movement that's already under way doesn't need their attention
        self.move_hand(table);
        let is_distracted = now < self.distracted_until;
        let is_busy = self.movement.is_some() || self.waiting_for.is_some();
        if !is_distracted && !is_busy {
            self.whack_something(table);
        }
    }

    // a new level gets their full attention, whatever they were thinking about while the card was up
    fn start_level(&mut self, table: &Table) {
        let board = table.board();
        self.config = GameConfig::for_level(self.difficulty, board.level);
        self.spots = vec![Spot::default(); board.holes.len()];
        self.distracted_until = table.elapsed();
        self.next_lapse_at = self.distracted_until + self.time_until_lapse();
    }

    fn read_card(&mut self, card: Overlay, table: &mut Table) {
        // whatever was going on in the garden is over
        self.spots.clear();
        self.movement = None;
        self.over_mole = None;
        self.swing = None;
        self.waiting_for = None;

        let now = table.elapsed();
        let Some(press_key_at) = self.press_key_at else {
            self.press_key_at = Some(now + self.vary(self.traits.card_ms));
            return;
        };
        if now < press_key_at {
            return;
        }
        table.press(match card {
            Overlay::Start { selected } if selected != self.difficulty => match self.difficulty {
                Difficulty::Easy => KeyCode::Char('1'),
                Difficulty::Medium => KeyCode::Char('2'),
                Difficulty::Hard => KeyCode::Char('3'),
            },
            _ => KeyCode::Enter,
        });
        // the start card doesn't go away at once, so give it time before trying again
        self.press_key_at = Some(now + self.vary(self.traits.card_ms));
    }

    // ---- Eyes ----

    // take in anything new on screen, though it takes a while longer to notice it
    fn look(&mut self, table: &Table) {
        let (now, board, layout) = (table.elapsed(), table.board(), table.layout());
        for (i, (hole, &area)) in board.holes.iter().zip(&layout.holes).enumerate() {
            let is_whacked = matches!(hole.mole_look, MoleLook::Whacked { .. });
            let can_whack = lines_showing(hole.mole_height, area) > 0 && !is_whacked;
            let look = can_whack.then_some(hole.mole_look);
            if look != self.spots[i].on_screen {
                self.spots[i].on_screen = look;
                let is_leaving = hole.leaving.is_some(); // the same for as long as it's up
                let mole = |look| SightKind::Mole { look, is_leaving };
                self.see(i, look.map_or(SightKind::Nothing, mole), now);
            }
        }
        if let Some(impact) = board.whacker.and_then(|whacker| whacker.impact)
            && let Some(swing) = self.swing.take()
        {
            // hitting the mole next door is still a miss
            let hit = impact.hit && swing.over == Some(swing.aimed_at);
            self.see(swing.aimed_at, SightKind::Landing { hit }, now);
        }
    }

    fn see(&mut self, hole: usize, kind: SightKind, now: Duration) {
        let is_looking_at_it = self.over_mole == Some(hole);
        let others = if is_looking_at_it {
            0
        } else {
            let known = |(i, spot): &(usize, &Spot)| *i != hole && spot.mole.is_some();
            self.spots.iter().enumerate().filter(known).count()
        };
        let reaction = self.traits.reaction_ms + self.traits.crowding_ms * others as f64;
        let starts_at = now.max(self.distracted_until); // it has to wait until they're looking
        let noticed_at = starts_at + self.vary(reaction).max(from_ms(FASTEST_REACTION_MS));
        // things at the same hole are noticed in the order they happened
        let unnoticed = &mut self.spots[hole].unnoticed;
        let last = unnoticed.back().map_or(noticed_at, |last| last.noticed_at);
        unnoticed.push_back(Sight {
            shown_at: now,
            noticed_at: noticed_at.max(last),
            kind,
        });
    }

    // ---- Mind ----

    // stop taking anything in for a while, including whatever they'd only half noticed
    fn lose_focus(&mut self, now: Duration) {
        let lapse = self.vary(self.traits.lapse_ms);
        self.distracted_until = now + lapse;
        self.next_lapse_at = self.distracted_until + self.time_until_lapse();
        for sight in self.spots.iter_mut().flat_map(|s| &mut s.unnoticed) {
            sight.noticed_at += lapse;
        }
    }

    // lapses come at random, so the times between them vary a lot
    fn time_until_lapse(&mut self) -> Duration {
        let chance = 1.0 - self.rng.random::<f64>(); // never 0.0
        from_ms(-chance.ln() * self.traits.focus_secs * 1000.0)
    }

    // let everything they've had time to notice sink in
    fn notice(&mut self, now: Duration) {
        for hole in 0..self.spots.len() {
            let is_due = |sight: &mut Sight| sight.noticed_at <= now;
            while let Some(sight) = self.spots[hole].unnoticed.pop_front_if(is_due) {
                self.take_in(hole, &sight, now);
            }
        }
    }

    fn take_in(&mut self, hole: usize, sight: &Sight, now: Duration) {
        let spot = &mut self.spots[hole];
        // they've clicked since, so it says nothing about how many more hits it needs
        let is_old = sight.shown_at <= spot.clicked_at;
        match sight.kind {
            SightKind::Nothing => spot.mole = None,
            SightKind::Mole { look, is_leaving } => {
                let hits_left = hits_needed(&self.config, look);
                match &mut spot.mole {
                    None => {
                        spot.mole = Some(KnownMole {
                            seen_at: now,
                            hits_left,
                            is_leaving,
                        });
                    }
                    // a mole winces the same however many hits it's had, so they go by their own count
                    Some(mole) if !is_old && look != MoleLook::Wincing => {
                        mole.hits_left = hits_left;
                    }
                    Some(_) => {}
                }
            }
            SightKind::Landing { hit: true } => {}
            SightKind::Landing { hit: false } => {
                if let Some(mole) = &mut spot.mole {
                    mole.hits_left += 1;
                }
                if self.over_mole == Some(hole) {
                    self.over_mole = None; // the mouse isn't where they thought
                }
            }
        }
        if self.waiting_for == Some(hole) && !is_old {
            self.waiting_for = None;
        }
    }

    // the mole to go for next: the one they've started on, or else one that's leaving, or else whichever
    // is quickest to finish off
    fn choose_hole(&self, now: Duration, holes: &[Rect]) -> Option<usize> {
        let is_staying = |hole: &usize| {
            let mole = self.spots[*hole].mole.as_ref();
            mole.is_none_or(|mole| !mole.is_leaving)
        };
        let is_target = |hole: &usize| {
            let mole = self.spots[*hole].mole.as_ref();
            mole.is_some_and(|mole| mole.hits_left > 0)
        };
        self.over_mole.filter(is_target).or_else(|| {
            let cost = |hole: &usize| self.cost_of(*hole, now, holes[*hole]);
            (0..self.spots.len()).filter(is_target).min_by(|a, b| {
                let by_cost = cost(a).total_cmp(&cost(b));
                is_staying(a).cmp(&is_staying(b)).then(by_cost)
            })
        })
    }

    // roughly how long a mole would take, in seconds, and more if it looks like getting away
    fn cost_of(&self, hole: usize, now: Duration, area: Rect) -> f64 {
        let Some(mole) = &self.spots[hole].mole else {
            return f64::INFINITY;
        };
        let wait = self.traits.reaction_ms * (1.0 - self.traits.confidence);
        let hitting = from_ms(self.traits.click_ms + wait) * mole.hits_left;
        let needed = (self.time_to_reach(area) + hitting).as_secs_f64();

        let stay = &self.config.mole_timings.up;
        let usual_stay = (*stay.start() + *stay.end()).as_secs_f64() / 2.0;
        let time_left = usual_stay - (now - mole.seen_at).as_secs_f64();
        needed + self.traits.foresight * (needed - time_left).max(0.0)
    }

    // ---- Hand ----

    fn move_hand(&mut self, table: &mut Table) {
        let Some(movement) = &self.movement else {
            return;
        };
        let (now, hole) = (table.elapsed(), movement.hole);
        let length = movement.ends_at - movement.started_at;
        let progress = (now - movement.started_at)
            .div_duration_f64(length)
            .min(1.0);
        self.hand = movement.from.towards(movement.to, progress);
        table.move_mouse(self.hand.cell());
        if self.spots[hole].mole.is_none() {
            self.movement = None; // it's gone, so there's no point carrying on
        } else if progress == 1.0 && now >= self.can_click_at {
            self.movement = None;
            self.over_mole = Some(hole);
            self.click(hole, table);
        }
    }

    // click on a mole that the mouse is already over, or set off for another
    fn whack_something(&mut self, table: &mut Table) {
        let now = table.elapsed();
        let (garden, holes) = {
            let layout = table.layout();
            (layout.garden, layout.holes.clone())
        };
        let Some(hole) = self.choose_hole(now, &holes) else {
            return;
        };
        if self.over_mole == Some(hole) {
            if now >= self.can_click_at {
                self.click(hole, table);
            }
            return;
        }
        // there's no need to wait before setting off, as the finger can recover on the way
        let aim = self.aim_at(holes[hole]);
        let to = Point {
            x: aim
                .x
                .clamp(garden.left().into(), f64::from(garden.right()) - 1.0),
            y: aim.y.clamp(
                2.0 * f64::from(garden.top()),
                2.0 * f64::from(garden.bottom()) - 1.0,
            ),
        };
        let usual_time = self.time_to_reach(holes[hole]).as_secs_f64() * 1000.0;
        self.over_mole = None;
        self.movement = Some(Movement {
            hole,
            from: self.hand,
            to,
            started_at: now,
            ends_at: now + self.vary(usual_time),
        });
    }

    fn click(&mut self, hole: usize, table: &mut Table) {
        let now = table.elapsed();
        let position = self.hand.cell();
        self.swing = Some(Swing {
            aimed_at: hole,
            over: table.layout().hole_at(position),
        });
        table.click(position);

        let spot = &mut self.spots[hole];
        spot.clicked_at = now;
        if let Some(mole) = &mut spot.mole {
            mole.hits_left = mole.hits_left.saturating_sub(1);
        }
        self.can_click_at = now + self.vary(self.traits.click_ms);
        if !self.rng.random_bool(self.traits.confidence) {
            self.waiting_for = Some(hole);
        }
    }

    // Fitts's law: it takes longer to reach something further away or smaller
    fn time_to_reach(&self, target: Rect) -> Duration {
        let distance = self.hand.distance_to(Point::middle_of(target));
        let bits = (distance / size_of(target) + 1.0).log2();
        from_ms(MOVE_START_MS + self.traits.ms_per_bit * bits)
    }

    // where they'd really click if they tried to click on the middle of something
    fn aim_at(&mut self, target: Rect) -> Point {
        let middle = Point::middle_of(target);
        let spread = self.traits.aim_error * TREMOR.hypot(AIM_SPREAD * size_of(target));
        Point {
            x: middle.x + spread * self.bell_curve(),
            y: middle.y + spread * self.bell_curve(),
        }
    }

    // ---- Being human ----

    // how long something takes this time, given how long it usually does
    fn vary(&mut self, usual_ms: f64) -> Duration {
        from_ms(usual_ms * self.form * self.around_one(TIMING_SPREAD))
    }

    // a random number that averages 1.0 and is never negative (from a log-normal distribution)
    fn around_one(&mut self, spread: f64) -> f64 {
        (spread * self.bell_curve() - spread.powi(2) / 2.0).exp()
    }

    // a random number that's usually within 1.0 of 0.0 (the Box-Muller transform)
    fn bell_curve(&mut self) -> f64 {
        let (a, b): (f64, f64) = self.rng.random();
        (-2.0 * (1.0 - a).ln()).sqrt() * (TAU * b).cos()
    }
}

fn from_ms(ms: f64) -> Duration {
    Duration::from_secs_f64(ms / 1000.0)
}

// how big a target is for Fitts's law, which goes by its shorter side
fn size_of(target: Rect) -> f64 {
    f64::from(target.width.min(2 * target.height))
}

// how many hits it takes to whack a mole, going by how it looks
fn hits_needed(config: &GameConfig, look: MoleLook) -> u32 {
    let hits = config.mole_hp.div_ceil(config.whacker_damage);
    match look {
        MoleLook::InSaucepan => hits,
        // it had a saucepan until the first hit
        MoleLook::Unhurt if config.has_saucepans => hits - 1,
        MoleLook::Unhurt => hits,
        // at least one, and they'll look again after that
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{AVERAGE, BEGINNER, EXPERT};
    use super::*;
    use crate::message_format::GameEvent;
    use rand::SeedableRng;

    const SAMPLES: usize = 1000;
    const DIFFICULTY: Difficulty = Difficulty::Medium;

    // never misjudges where a mole is, so every click is on the hole they meant
    const PERFECT_AIM: Traits = Traits {
        aim_error: 0.0,
        ..AVERAGE
    };

    fn person(traits: Traits) -> Person {
        Person::new(traits, DIFFICULTY, SmallRng::seed_from_u64(1))
    }

    // a click meant for a hole, wherever it landed
    #[derive(Debug)]
    struct Click {
        at: Duration,
        hole: usize,
        position: Position,
        up: Vec<bool>, // which holes had a mole to whack, in view, at the time
        shown_at: Option<Duration>, // when a mole last came into view there
        hit: bool,
        whacked: bool,
    }

    #[derive(Debug, Default)]
    struct Session {
        clicks: Vec<Click>,
        sightings: Vec<(Duration, Duration)>, // when each mole came into view & was noticed
        lapses: Vec<(Duration, Duration)>,    // when each started & ended
        events: Vec<GameEvent>,
        levels: Vec<Duration>,           // when each started
        cards: Vec<(Overlay, Duration)>, // and how long each was up
    }

    impl Session {
        fn whacks(&self) -> usize {
            let is_whack = |event: &&GameEvent| matches!(event, GameEvent::MoleWhacked { .. });
            self.events.iter().filter(is_whack).count()
        }

        // the first click meant for each mole
        fn first_clicks(&self) -> Vec<&Click> {
            let mut first: Vec<&Click> = vec![];
            for click in &self.clicks {
                let mole = |click: &Click| (click.hole, click.shown_at);
                if !first.iter().any(|other| mole(other) == mole(click)) {
                    first.push(click);
                }
            }
            first
        }

        // each click & the next, if they're part of the same level
        fn pairs(&self) -> impl Iterator<Item = (&Click, &Click)> {
            let pairs = self.clicks.windows(2).map(|pair| (&pair[0], &pair[1]));
            pairs.filter(|(a, b)| !self.levels.iter().any(|level| (a.at..b.at).contains(level)))
        }

        // how much of the time between two moments they were paying attention for
        fn attention(&self, from: Duration, to: Duration) -> Duration {
            let lost = self.lapses.iter().map(|&(start, end)| {
                let (start, end) = (start.max(from), end.min(to));
                end.saturating_sub(start)
            });
            to - from - lost.sum::<Duration>()
        }
    }

    // sit somebody down for a while & watch what they do
    async fn watch(traits: Traits, seed: u64, seconds: u64) -> Session {
        let mut table = Table::new(seed, 80, 24).await.skipping_pictures();
        let mut person = person(traits);
        let mut session = Session::default();
        let mut shown_at: Vec<Option<Duration>> = vec![];
        let mut up: Vec<bool> = vec![];
        let mut card: Option<(Overlay, Duration)> = None;
        while table.elapsed() < Duration::from_secs(seconds) {
            let now = table.elapsed();
            let was_distracted = now < person.distracted_until;
            person.play(&mut table);
            if !was_distracted && now < person.distracted_until {
                session.lapses.push((now, person.distracted_until));
            }
            for (spot, shown_at) in person.spots.iter().zip(&shown_at) {
                if spot.mole.as_ref().is_some_and(|mole| mole.seen_at == now) {
                    let shown_at = shown_at.expect("only moles that have been in view");
                    session.sightings.push((shown_at, now));
                }
            }
            let hole = person.spots.iter().position(|spot| spot.clicked_at == now);
            let position = person.hand.cell();
            let events = table.tick().await;
            if let Some(hole) = hole {
                let hit = |event: &GameEvent| matches!(event, GameEvent::MoleHit { .. });
                let whacked = |event: &GameEvent| matches!(event, GameEvent::MoleWhacked { .. });
                session.clicks.push(Click {
                    at: now,
                    hole,
                    position,
                    up: up.clone(),
                    shown_at: shown_at[hole],
                    hit: events.iter().any(hit),
                    whacked: events.iter().any(whacked),
                });
            }

            let now = table.elapsed();
            if table.overlay() != card.map(|(overlay, _)| overlay) {
                if let Some((overlay, since)) = card {
                    session.cards.push((overlay, now - since));
                }
                card = table.overlay().map(|overlay| (overlay, now));
                if card.is_none() {
                    session.levels.push(now);
                }
            }

            let (board, layout) = (table.board(), table.layout());
            shown_at.resize(board.holes.len(), None);
            up.resize(board.holes.len(), false);
            for (i, hole) in board.holes.iter().enumerate() {
                let is_whacked = matches!(hole.mole_look, MoleLook::Whacked { .. });
                let is_up = lines_showing(hole.mole_height, layout.holes[i]) > 0 && !is_whacked;
                if is_up && !up[i] {
                    shown_at[i] = Some(now);
                }
                up[i] = is_up;
            }
            session.events.extend(events);
        }
        session
    }

    #[tokio::test]
    async fn only_clicks_holes_where_they_have_had_time_to_see_a_mole() {
        for traits in [BEGINNER, AVERAGE, EXPERT] {
            let traits = Traits {
                aim_error: 0.0,
                ..traits
            };
            let clicks = watch(traits, 1, 40).await.clicks;

            assert!(clicks.len() > 5, "{clicks:?}");
            for click in clicks {
                let shown_at = click.shown_at.expect("they've seen a mole there");
                let reaction = Duration::from_millis(FASTEST_REACTION_MS as u64);
                assert!(click.at - shown_at >= reaction, "{click:?}");
            }
        }
    }

    #[tokio::test]
    async fn a_slow_reaction_delays_the_first_click_on_a_mole() {
        let average_delay = async |reaction_ms| {
            let traits = Traits {
                reaction_ms,
                ..PERFECT_AIM
            };
            let session = watch(traits, 1, 40).await;
            let first_clicks = session.first_clicks();
            let delays = first_clicks.iter().map(|c| c.at - c.shown_at.unwrap());
            delays.sum::<Duration>().as_secs_f64() / first_clicks.len() as f64
        };

        assert!(average_delay(600.0).await > average_delay(200.0).await + 0.2);
    }

    // their fastest is about half their average, once their form & luck are both good
    #[tokio::test]
    async fn clicks_no_faster_than_they_can_wherever_they_click_next() {
        let traits = Traits {
            confidence: 1.0,
            click_ms: 600.0,
            ..PERFECT_AIM
        };
        let session = watch(traits, 1, 40).await;

        let gaps = session.pairs().map(|(a, b)| b.at - a.at);
        let quickest = gaps.min().expect("a few clicks");
        assert!((300..600).contains(&quickest.as_millis()), "{quickest:?}");
    }

    #[tokio::test]
    async fn a_careful_player_waits_to_see_what_each_click_did() {
        let traits = Traits {
            confidence: 0.0,
            reaction_ms: 600.0,
            click_ms: 100.0,
            ..PERFECT_AIM
        };
        let session = watch(traits, 1, 40).await;

        let quickest = session.pairs().map(|(a, b)| b.at - a.at).min();
        assert!(quickest.expect("a few clicks") >= Duration::from_millis(300));
    }

    #[tokio::test]
    async fn the_hand_sets_off_for_the_next_mole_while_the_finger_recovers() {
        let traits = Traits {
            confidence: 1.0,
            reaction_ms: 200.0,
            click_ms: 800.0,
            focus_secs: 10_000.0,
            ..PERFECT_AIM
        };
        let session = watch(traits, 1, 60).await;

        let average = |gaps: Vec<Duration>| {
            assert!(gaps.len() >= 5, "{gaps:?}");
            gaps.iter().sum::<Duration>().as_secs_f64() / gaps.len() as f64
        };
        let gaps = |is_wanted: &dyn Fn(&Click, &Click) -> bool| {
            let pairs = session.pairs().filter(|(a, b)| is_wanted(a, b));
            average(pairs.map(|(a, b)| b.at - a.at).collect())
        };
        let same_mole = gaps(&|a, b| a.hole == b.hole);
        // one they already knew about, so there was nothing else to wait for
        let known_for = Duration::from_millis(600);
        let next_mole = gaps(&|a, b| a.hole != b.hole && b.shown_at.unwrap() + known_for < a.at);
        assert!(next_mole < same_mole + 0.1, "{next_mole} {same_mole}");
    }

    #[tokio::test]
    async fn finishes_off_a_mole_before_starting_on_another() {
        let session = watch(PERFECT_AIM, 1, 40).await;

        let started_on = |(a, b): &(&Click, &Click)| a.hit && !a.whacked && b.up[a.hole];
        let pairs: Vec<_> = session.pairs().filter(started_on).collect();
        assert!(pairs.len() > 5, "{pairs:?}");
        for (a, b) in pairs {
            assert_eq!(a.hole, b.hole, "{a:?} {b:?}");
        }
    }

    #[test]
    fn goes_for_a_mole_that_is_leaving_before_a_nearer_one() {
        let mut person = person(AVERAGE);
        let holes = [Rect::new(0, 0, 13, 4), Rect::new(60, 0, 13, 4)];
        let known = |is_leaving| KnownMole {
            seen_at: Duration::ZERO,
            hits_left: 2,
            is_leaving,
        };
        for (is_leaving, expected) in [(false, 0), (true, 1)] {
            person.spots = [false, is_leaving]
                .map(|is_leaving| Spot {
                    mole: Some(known(is_leaving)),
                    ..Spot::default()
                })
                .to_vec();
            assert_eq!(person.choose_hole(Duration::ZERO, &holes), Some(expected));
        }
    }

    #[tokio::test]
    async fn notices_a_mole_that_is_leaving() {
        let mut table = Table::new(1, 80, 24).await.skipping_pictures();
        let mut person = person(AVERAGE);
        let mut noticed = 0;
        while table.elapsed() < Duration::from_secs(40) {
            // just watching, so that some of them get to their last pop-up
            if table.overlay().is_some() {
                person.play(&mut table);
            } else {
                if person.spots.is_empty() {
                    person.start_level(&table);
                }
                person.look(&table);
                person.notice(table.elapsed());
                let moles = person.spots.iter().filter_map(|spot| spot.mole.as_ref());
                noticed = noticed.max(moles.filter(|mole| mole.is_leaving).count());
            }
            table.tick().await;
        }
        assert!(noticed > 0);
    }

    #[tokio::test]
    async fn notices_a_miss_and_aims_again() {
        let traits = Traits {
            aim_error: 3.0,
            confidence: 0.0,
            ..AVERAGE
        };
        let session = watch(traits, 1, 60).await;

        // while the mole they missed is still there
        let missed = |(a, b): &(&Click, &Click)| !a.hit && a.up[a.hole] && b.up[a.hole];
        let pairs: Vec<_> = session.pairs().filter(missed).collect();
        assert!(pairs.len() > 5, "{pairs:?}");
        let same_mole = pairs.iter().filter(|(a, b)| a.hole == b.hole).count();
        assert!(same_mole * 2 > pairs.len(), "{pairs:?}");
        let same_place = pairs.iter().filter(|(a, b)| a.position == b.position);
        assert!(same_place.count() * 4 < pairs.len(), "{pairs:?}");
    }

    #[test]
    fn far_and_small_targets_take_longer_to_reach() {
        let person = person(AVERAGE);
        let near = person.time_to_reach(Rect::new(10, 0, 20, 10));

        assert!(person.time_to_reach(Rect::new(60, 0, 20, 10)) > near);
        // the middle is in the same place
        assert!(person.time_to_reach(Rect::new(15, 2, 10, 5)) > near);
        // further on screen, as a line is taller than a column is wide
        let (across, down) = (Rect::new(30, 0, 4, 2), Rect::new(0, 30, 4, 2));
        assert!(person.time_to_reach(down) > person.time_to_reach(across));
    }

    #[test]
    fn small_moles_are_missed_more_often_and_worse_aim_misses_more() {
        let misses = |aim_error, target: Rect| {
            let mut person = person(Traits {
                aim_error,
                ..AVERAGE
            });
            let is_miss = |_: &usize| {
                let aim = person.aim_at(target);
                !target.contains(aim.cell())
            };
            (0..SAMPLES).filter(is_miss).count()
        };
        let (small, large) = (Rect::new(40, 20, 7, 3), Rect::new(40, 20, 27, 10));

        assert!(misses(1.0, small) > misses(1.0, large) * 2);
        assert!(misses(1.0, large) < SAMPLES / 10);
        assert!(misses(2.0, large) > misses(1.0, large));
        assert_eq!(misses(0.0, small), 0);
    }

    #[test]
    fn everyone_has_good_and_bad_games() {
        let averages = (0..20).map(|seed| {
            let mut person = Person::new(AVERAGE, DIFFICULTY, SmallRng::seed_from_u64(seed));
            let times = (0..SAMPLES).map(|_| person.vary(1000.0).as_secs_f64());
            times.sum::<f64>() / SAMPLES as f64
        });

        let (quickest, slowest) = averages.fold((f64::MAX, 0.0_f64), |(low, high), average| {
            (low.min(average), high.max(average))
        });
        assert!((0.7..0.95).contains(&quickest), "{quickest}");
        assert!((1.05..1.4).contains(&slowest), "{slowest}");
    }

    #[tokio::test]
    async fn lapses_of_attention_cost_whacks() {
        let whacks = async |focus_secs| {
            let traits = Traits {
                focus_secs,
                lapse_ms: 3000.0,
                ..PERFECT_AIM
            };
            watch(traits, 1, 40).await.whacks()
        };

        assert!(whacks(2.0).await < whacks(1000.0).await);
    }

    #[tokio::test]
    async fn nothing_sinks_in_during_a_lapse() {
        let traits = Traits {
            reaction_ms: 1000.0,
            focus_secs: 2.0,
            lapse_ms: 1000.0,
            ..PERFECT_AIM
        };
        let session = watch(traits, 1, 60).await;

        let interrupted =
            |&&(shown_at, at): &&(_, _)| session.attention(shown_at, at) < at - shown_at;
        let sightings: Vec<_> = session.sightings.iter().filter(interrupted).collect();
        assert!(sightings.len() > 5, "{sightings:?}");
        for &(shown_at, at) in sightings {
            // they still need all of their usual time to react
            let attention = session.attention(shown_at, at);
            assert!(attention >= Duration::from_millis(500), "{attention:?}");
        }
    }

    #[tokio::test]
    async fn a_level_never_starts_in_the_middle_of_a_lapse() {
        // they'd have lost interest long before the start card goes
        let traits = Traits {
            focus_secs: 0.5,
            ..AVERAGE
        };
        let session = watch(traits, 1, 10).await;

        assert!(session.lapses[0].0 > session.levels[0], "{session:?}");
    }

    #[tokio::test]
    async fn chooses_their_difficulty_and_pauses_at_every_card_before_moving_on() {
        let session = watch(EXPERT, 1, 60).await;

        let selected = Overlay::Start {
            selected: DIFFICULTY,
        };
        assert_eq!(session.cards[0].0, selected);
        assert!(session.cards.len() > 1, "{:?}", session.cards);
        for (card, up_for) in session.cards {
            assert!(up_for >= Duration::from_millis(500), "{card:?}: {up_for:?}");
        }
    }

    #[tokio::test]
    async fn a_better_player_whacks_more_moles() {
        let mut whacks = [0; 3];
        for seed in 1..=2 {
            for (total, traits) in whacks.iter_mut().zip([BEGINNER, AVERAGE, EXPERT]) {
                *total += watch(traits, seed, 40).await.whacks();
            }
        }

        assert!(
            whacks.is_sorted_by(|worse, better| worse < better),
            "{whacks:?}"
        );
    }

    #[tokio::test]
    async fn plays_the_same_way_every_time_from_the_same_seed() {
        let events = watch(AVERAGE, 1, 30).await.events;

        assert_eq!(events, watch(AVERAGE, 1, 30).await.events);
        assert_ne!(events, watch(AVERAGE, 2, 30).await.events);
    }

    #[test]
    fn knows_how_many_hits_a_mole_needs() {
        for difficulty in Difficulty::ALL {
            let config = GameConfig::for_level(difficulty, 1);
            let hits = config.mole_hp.div_ceil(config.whacker_damage);
            let fresh = if config.has_saucepans {
                MoleLook::InSaucepan
            } else {
                MoleLook::Unhurt
            };
            assert_eq!(hits_needed(&config, fresh), hits);
        }
    }
}
