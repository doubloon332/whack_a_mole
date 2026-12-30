// Report - collects what the bots found out & sums it up for a person to read

use super::players::Player;
use crate::config::{Difficulty, NUM_LEVELS};

use tokio::sync::mpsc;

use std::collections::BTreeMap;

// what a bot found out, sent from the bots -> Report
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    Game(GameResult),       // one of the players finished a game
    Hunt,                   // a bug hunter finished a game without finding anything
    BrokenRule(BrokenRule), // a bug hunter's game went wrong
}

// how a player's game went
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameResult {
    pub player: Player,
    pub difficulty: Difficulty,
    pub won: bool,
    pub escapes: Vec<u32>, // in each level that was reached, so the last is where the game ended
}

// something that should never happen, and how to see it happen again
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenRule {
    pub rule: &'static str,
    pub detail: String, // what happened instead
    pub seed: u64,
}

#[derive(Debug)]
pub struct Report {
    finding_rx: mpsc::Receiver<Finding>,
    games: Vec<GameResult>,
    hunts: usize,
    broken_rules: Vec<BrokenRule>,
}

impl Report {
    pub fn new(finding_rx: mpsc::Receiver<Finding>) -> Self {
        Self {
            finding_rx,
            games: vec![],
            hunts: 0,
            broken_rules: vec![],
        }
    }

    // listen until every bot has finished, then sum up
    pub async fn run(mut self) -> String {
        while let Some(finding) = self.finding_rx.recv().await {
            match finding {
                Finding::Game(result) => self.games.push(result),
                Finding::Hunt => self.hunts += 1,
                Finding::BrokenRule(broken) => self.broken_rules.push(broken),
            }
        }
        [self.bugs(), self.balance()].join("\n")
    }

    // every rule that was broken, with the lowest seed, so that it doesn't matter which bot was quickest
    fn bugs(&self) -> String {
        let num_games = self.hunts + self.broken_rules.len();
        let mut by_rule = BTreeMap::<_, Vec<_>>::new();
        for broken in &self.broken_rules {
            by_rule.entry(broken.rule).or_default().push(broken);
        }
        if by_rule.is_empty() {
            return format!("No bugs in {num_games} games of random clicks and keys.\n");
        }

        let mut text = format!("{} rules broken in {num_games} games.\n", by_rule.len());
        for (rule, broken) in by_rule {
            let example = broken.iter().min_by_key(|broken| broken.seed);
            let example = example.expect("a rule is only listed once it's been broken");
            text += &format!(
                "\n{rule} ({} games)\n  {}\n  To see it again: cargo run --release -- playtest {}\n",
                broken.len(),
                example.detail,
                example.seed
            );
        }
        text
    }

    // how each player got on, one line for each difficulty
    fn balance(&self) -> String {
        let levels: String = (1..=NUM_LEVELS).map(|n| format!("{n:>6}")).collect();
        let mut text = format!(
            "{:46}  Average escapes on level\n{:<10}{:<12}{:>5}   {:<16}{levels}\n",
            "", "Player", "Difficulty", "Wins", "Mostly loses on"
        );
        for player in Player::ALL {
            for difficulty in Difficulty::ALL {
                let is_theirs =
                    |game: &&GameResult| (game.player, game.difficulty) == (player, difficulty);
                let games: Vec<_> = self.games.iter().filter(is_theirs).collect();
                if !games.is_empty() {
                    text += &balance_line(player, difficulty, &games);
                }
            }
        }
        text
    }
}

fn balance_line(player: Player, difficulty: Difficulty, games: &[&GameResult]) -> String {
    let wins = games.iter().filter(|game| game.won).count();
    let losses_on = |level: &usize| {
        let lost_here = |game: &&&GameResult| !game.won && game.escapes.len() == *level;
        games.iter().filter(lost_here).count()
    };
    let levels = 1..=NUM_LEVELS as usize;
    let mostly_loses_on = levels
        .clone()
        .filter(|level| losses_on(level) > 0)
        .max_by_key(losses_on)
        .map_or("-".into(), |level| format!("level {level}"));
    let escapes: String = levels
        .map(|level| {
            let escapes: Vec<_> = games
                .iter()
                .filter_map(|game| game.escapes.get(level - 1))
                .collect();
            if escapes.is_empty() {
                return format!("{:>6}", "-");
            }
            let average = f64::from(escapes.iter().copied().sum::<u32>()) / escapes.len() as f64;
            format!("{average:>6.1}")
        })
        .collect();
    format!(
        "{:<10}{:<12}{:>4.0}%   {mostly_loses_on:<16}{escapes}\n",
        player.name(),
        difficulty.name(),
        100.0 * wins as f64 / games.len() as f64,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn report_on(findings: impl IntoIterator<Item = Finding>) -> String {
        let (finding_tx, finding_rx) = mpsc::channel(100);
        for finding in findings {
            finding_tx.try_send(finding).unwrap();
        }
        drop(finding_tx);
        Report::new(finding_rx).run().await
    }

    fn game(player: Player, won: bool, escapes: &[u32]) -> Finding {
        Finding::Game(GameResult {
            player,
            difficulty: Difficulty::Hard,
            won,
            escapes: escapes.to_vec(),
        })
    }

    fn broken(rule: &'static str, seed: u64) -> Finding {
        Finding::BrokenRule(BrokenRule {
            rule,
            detail: format!("detail {seed}"),
            seed,
        })
    }

    #[tokio::test]
    async fn sums_up_each_players_games_on_each_difficulty() {
        let report = report_on([
            game(Player::Beginner, false, &[10, 50]),
            game(Player::Beginner, false, &[20, 50]),
            game(Player::Beginner, false, &[50]),
            game(Player::Beginner, true, &[0, 10, 20, 30, 40]),
            game(Player::Expert, true, &[0, 0, 0, 0, 1]),
        ])
        .await;

        let line = |player: &str| {
            let line = report.lines().find(|line| line.starts_with(player));
            let words = line.expect("a line for the player").split_whitespace();
            words.collect::<Vec<_>>().join(" ")
        };
        // average escapes only count the games that got as far as that level
        assert_eq!(
            line("Beginner"),
            "Beginner Hard 25% level 2 20.0 36.7 20.0 30.0 40.0"
        );
        assert_eq!(line("Expert"), "Expert Hard 100% - 0.0 0.0 0.0 0.0 1.0");
    }

    #[tokio::test]
    async fn players_and_difficulties_are_in_the_same_order_however_they_finished() {
        let result = |player, difficulty| {
            Finding::Game(GameResult {
                player,
                difficulty,
                won: false,
                escapes: vec![50],
            })
        };
        let report = report_on([
            result(Player::Expert, Difficulty::Hard),
            result(Player::Beginner, Difficulty::Hard),
            result(Player::Expert, Difficulty::Easy),
            result(Player::Beginner, Difficulty::Easy),
        ])
        .await;

        let lines: Vec<_> = report
            .lines()
            .filter(|line| line.starts_with("Beginner") || line.starts_with("Expert"))
            .map(|line| line.split_whitespace().take(2).collect::<Vec<_>>())
            .collect();
        assert_eq!(
            lines,
            [
                ["Beginner", "Easy"],
                ["Beginner", "Hard"],
                ["Expert", "Easy"],
                ["Expert", "Hard"]
            ]
        );
    }

    #[tokio::test]
    async fn says_when_no_bugs_were_found() {
        let report = report_on([Finding::Hunt, Finding::Hunt]).await;

        assert!(report.contains("No bugs in 2 games"), "{report}");
    }

    #[tokio::test]
    async fn lists_each_broken_rule_once_with_how_to_see_it_again() {
        let report = report_on([
            broken("Score never drops", 9),
            broken("Score never drops", 7),
            Finding::Hunt,
            broken("Escapes never drop", 8),
        ])
        .await;

        assert!(report.contains("2 rules broken in 4 games"), "{report}");
        assert_eq!(report.matches("Score never drops").count(), 1);
        assert!(report.contains("Score never drops (2 games)"), "{report}");
        // the lowest seed, so that the report doesn't depend on which bot was quickest
        assert!(report.contains("detail 7"), "{report}");
        assert!(report.contains("cargo run --release -- playtest 7"));
        assert!(report.contains("cargo run --release -- playtest 8"));
    }
}
