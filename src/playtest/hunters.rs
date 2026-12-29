// Bug hunters - click & press keys at random, checking that the game's rules hold after every tick

use super::report::Finding;

use tokio::sync::mpsc;

// play every game, reporting how each one went
pub async fn run(_finding_tx: mpsc::Sender<Finding>) {}

// play one game again, returning the story of how it went
pub async fn replay(seed: u64) -> String {
    format!("Nobody has hunted with seed {seed} yet")
}
