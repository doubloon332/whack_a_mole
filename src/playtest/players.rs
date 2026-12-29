// Players - play to win, knowing only what's on screen, with a person's limits

use super::report::Finding;

use tokio::sync::mpsc;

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
}

// play every game, reporting how each one went
pub async fn run(_finding_tx: mpsc::Sender<Finding>) {}
