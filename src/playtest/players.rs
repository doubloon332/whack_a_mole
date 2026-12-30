// Players - play to win, knowing only what's on screen, with a person's limits

mod person;

use person::Person;

use super::report::{Finding, GameResult};
use super::table::Table;
use crate::config::Difficulty;
use crate::message_format::GameEvent;

use rand::SeedableRng;
use rand::rngs::SmallRng;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use std::num::NonZero;
use std::thread;

// ---- Settings to tune ----

// More games make the win rates steadier, but take longer.
const GAMES_PER_DIFFICULTY: u64 = 120; // for each player
// The first game's seed; every player gets the same ones. Change it to see how much is down to luck.
const FIRST_SEED: u64 = 1;
// A large terminal window. Smaller ones have smaller moles, which are harder to hit.
const SCREEN: (u16, u16) = (160, 50);

// What makes one person better at this than another. Times are averages, in milliseconds.
#[derive(Debug, Clone, Copy)]
pub struct Traits {
    // From something changing on screen to knowing about it. Higher is harder. Pressing a button at a
    // flash of light takes most people 200 to 300, and about 100 more if they have to see which it was.
    reaction_ms: f64,
    // Added to that for every other mole they're keeping an eye on. Higher is harder. Looking for one
    // thing among others usually takes 20 to 50 for each of them.
    crowding_ms: f64,
    // How long they go between lapses of attention, in seconds. Lower is harder. This is a guess.
    focus_secs: f64,
    // How long a lapse lasts. Higher is harder. This is a guess.
    lapse_ms: f64,
    // Fitts's law: how much longer the hand takes each time the distance to a mole doubles, or its
    // size halves. Higher is harder. Studies of people using a mouse find 200 to 270.
    ms_per_bit: f64,
    // How far from the middle of a mole they click, where 1.0 is typical. Higher is harder.
    aim_error: f64,
    // Between one click and the next. Higher is harder. Clicking as fast as they can, most people
    // manage 6 or 7 a second, which is about 150.
    click_ms: f64,
    // How often they carry on without waiting to see what a click did, 0.0 to 1.0. Lower is harder.
    confidence: f64,
    // How much they avoid moles that are about to go, where 0.0 is not at all. Lower is harder.
    foresight: f64,
    // How long they look at a card. It makes no difference to how hard the game is.
    card_ms: f64,
}

const BEGINNER: Traits = Traits {
    reaction_ms: 450.0,
    crowding_ms: 50.0,
    focus_secs: 15.0,
    lapse_ms: 1000.0,
    ms_per_bit: 300.0,
    aim_error: 1.4,
    click_ms: 260.0,
    confidence: 0.1,
    foresight: 0.0,
    card_ms: 4000.0,
};

const AVERAGE: Traits = Traits {
    reaction_ms: 350.0,
    crowding_ms: 35.0,
    focus_secs: 25.0,
    lapse_ms: 800.0,
    ms_per_bit: 230.0,
    aim_error: 1.0,
    click_ms: 190.0,
    confidence: 0.5,
    foresight: 0.5,
    card_ms: 3000.0,
};

const EXPERT: Traits = Traits {
    reaction_ms: 250.0,
    crowding_ms: 20.0,
    focus_secs: 60.0,
    lapse_ms: 500.0,
    ms_per_bit: 170.0,
    aim_error: 0.8,
    click_ms: 130.0,
    confidence: 0.9,
    foresight: 1.0,
    card_ms: 1500.0,
};

// The only one to tune, to match how the designer's own games went: comfortable wins on Easy, and on Hard
// usually losing late in level 4 or some way into level 5. That comes out a little slower than Average.
const YOU: Traits = Traits {
    reaction_ms: 370.0,
    crowding_ms: 40.0,
    focus_secs: 20.0,
    lapse_ms: 800.0,
    ms_per_bit: 240.0,
    aim_error: 1.1,
    click_ms: 200.0,
    confidence: 0.5,
    foresight: 0.5,
    card_ms: 3000.0,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Player {
    Beginner,
    Average,
    Expert,
    You, // the game's designer, to compare with how their own games went
}

impl Player {
    pub const ALL: [Self; 4] = [Self::Beginner, Self::Average, Self::Expert, Self::You];

    pub fn name(self) -> &'static str {
        match self {
            Self::Beginner => "Beginner",
            Self::Average => "Average",
            Self::Expert => "Expert",
            Self::You => "You",
        }
    }

    fn traits(self) -> Traits {
        match self {
            Self::Beginner => BEGINNER,
            Self::Average => AVERAGE,
            Self::Expert => EXPERT,
            Self::You => YOU,
        }
    }
}

// one game to be played
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fixture {
    player: Player,
    difficulty: Difficulty,
    seed: u64,
    screen: (u16, u16),
}

// play every game, reporting how each one went
pub async fn run(finding_tx: mpsc::Sender<Finding>) {
    play_all(fixtures(), finding_tx).await;
}

fn fixtures() -> Vec<Fixture> {
    let mut fixtures = vec![];
    for player in Player::ALL {
        for difficulty in Difficulty::ALL {
            fixtures.extend(
                (FIRST_SEED..)
                    .take(GAMES_PER_DIFFICULTY as usize)
                    .map(|seed| Fixture {
                        player,
                        difficulty,
                        seed,
                        screen: SCREEN,
                    }),
            );
        }
    }
    fixtures
}

// play about as many games at once as there are cores, each as its own task
async fn play_all(fixtures: Vec<Fixture>, finding_tx: mpsc::Sender<Finding>) {
    let max_at_once = thread::available_parallelism().map_or(1, NonZero::get);
    let mut games = JoinSet::new();
    for fixture in fixtures {
        if games.len() == max_at_once {
            finish_one(&mut games).await;
        }
        let finding_tx = finding_tx.clone();
        games.spawn(async move {
            let result = play(fixture).await;
            // only fails if there's nobody left to tell
            let _ = finding_tx.send(Finding::Game(result)).await;
        });
    }
    while !games.is_empty() {
        finish_one(&mut games).await;
    }
}

async fn finish_one(games: &mut JoinSet<()>) {
    if let Some(result) = games.join_next().await {
        result.expect("a game shouldn't crash");
    }
}

// play from the start card to a win or a loss
async fn play(fixture: Fixture) -> GameResult {
    let Fixture {
        player,
        difficulty,
        seed,
        screen: (width, height),
    } = fixture;
    let table = Table::new(seed, width, height).await;
    let mut table = table.skipping_pictures();
    // not the same seed as the game's, or the moles & the player would have the same luck
    let mut person = Person::new(player.traits(), difficulty, SmallRng::seed_from_u64(!seed));
    let mut escapes = vec![];
    loop {
        person.play(&mut table);
        for event in table.tick().await {
            let won = event == GameEvent::Won;
            if won || matches!(event, GameEvent::LevelCleared | GameEvent::Lost) {
                escapes.push(table.board().escapes);
            }
            if won || event == GameEvent::Lost {
                return GameResult {
                    player,
                    difficulty,
                    won,
                    escapes,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GameConfig;

    // Beginner soon loses on Hard & a small screen, so these are quick
    fn short_game(seed: u64) -> Fixture {
        Fixture {
            player: Player::Beginner,
            difficulty: Difficulty::Hard,
            seed,
            screen: (80, 24),
        }
    }

    #[test]
    fn everyone_plays_the_same_games_on_every_difficulty() {
        let fixtures = fixtures();

        for player in Player::ALL {
            for difficulty in Difficulty::ALL {
                let seeds: Vec<_> = fixtures
                    .iter()
                    .filter(|game| (game.player, game.difficulty) == (player, difficulty))
                    .map(|game| game.seed)
                    .collect();
                let expected: Vec<_> = (FIRST_SEED..).take(GAMES_PER_DIFFICULTY as usize).collect();
                assert_eq!(seeds, expected);
            }
        }
    }

    #[tokio::test]
    async fn a_game_is_played_to_the_end_and_counts_the_escapes_on_each_level() {
        let result = play(short_game(1)).await;

        assert_eq!(result.player, Player::Beginner);
        assert_eq!(result.difficulty, Difficulty::Hard);
        let max_escapes = GameConfig::default().max_escapes;
        let (last, cleared) = result.escapes.split_last().expect("they reached level 1");
        assert_eq!(*last >= max_escapes, !result.won);
        assert!(cleared.iter().all(|escapes| *escapes < max_escapes));
    }

    #[tokio::test]
    async fn every_game_is_reported_once_and_the_same_seeds_always_go_the_same() {
        let fixtures = Difficulty::ALL.map(|difficulty| Fixture {
            difficulty,
            ..short_game(1)
        });
        let mut expected = vec![];
        for fixture in &fixtures {
            let finding = Finding::Game(play(*fixture).await);
            // or it wouldn't show if one was played twice & another left out
            assert!(!expected.contains(&finding), "{finding:?}");
            expected.push(finding);
        }
        let (finding_tx, mut finding_rx) = mpsc::channel(10);

        play_all(fixtures.to_vec(), finding_tx).await;

        // in whatever order they finished
        while let Some(finding) = finding_rx.recv().await {
            let same = expected.iter().position(|other| *other == finding);
            expected.remove(same.unwrap_or_else(|| panic!("{finding:?} isn't in {expected:?}")));
        }
        assert_eq!(expected, []);
    }
}
