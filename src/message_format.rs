// Message formats for cross-task communication

use ratatui::layout::{Position, Rect};

// something that happened in the game, sent from Game -> Journal
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameEvent {
    LevelStarted {
        level: u32,
    },
    MoleHit {
        name: String,
        damage: u32,
        hp_left: u32, // a hit that leaves 0 is followed by MoleWhacked
    },
    MoleWhacked {
        name: String,
    },
    MoleEscaped {
        name: String,
    },
    Missed, // the whacker came down on nothing
    Won,
    Lost,
}

// where each hole was last drawn, in screen cells, sent from Renderer -> Game
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardLayout {
    pub holes: Vec<Rect>, // in the same order as BoardSnapshot's holes
}

impl BoardLayout {
    pub fn hole_at(&self, position: Position) -> Option<usize> {
        // holes overlap on tiny screens, where the last one drawn is on top
        self.holes.iter().rposition(|area| area.contains(position))
    }
}

#[derive(Debug)]
// message to be passed between Game & Renderer
pub enum RenderMessage {
    Panel(PanelUpdate),
    Resize, // the terminal changed size, so the screen needs a redraw
}

// what panel to update & with what - used with RenderMessage
#[derive(Debug)]
pub struct PanelUpdate {
    pub target: PanelKind,
    pub op: PanelOps,
}

#[derive(Debug)]
// differing contents for Debug/Status (text) & Game (game board)
pub enum PanelContent {
    Text(String),
    Board(BoardSnapshot),
}

#[derive(Debug, Clone, Default)]
// game board updates from Game -> Renderer
pub struct BoardSnapshot {
    pub holes: Vec<HoleSnapshot>,
    pub score: u32,
    pub escapes: u32,
    pub max_escapes: u32,
}

#[derive(Debug, Clone)]
// a hole's position on the board & how far out its mole is
pub struct HoleSnapshot {
    pub pos_x: u16,
    pub pos_y: u16,
    pub mole_height: f32, // 0.0 (hidden) to 1.0 (fully up)
}

#[derive(Debug)]
pub enum PanelOps {
    Game(GamePanelOp),
    Text(TextPanelOp),
}

// operations to be performed on Status or Debug panel contents
#[derive(Debug)]
pub enum TextPanelOp {
    Append(String),
    Replace(String),
    Clear,
}

#[derive(Debug)]
// operations to be performed on the game board
pub enum GamePanelOp {
    Replace(BoardSnapshot),
    Clear,
}

// Shared understanding of panels for message routing
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    Game,
    Status,
    Debug,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_hole_drawn_on_top_where_holes_overlap() {
        let layout = BoardLayout {
            holes: vec![Rect::new(0, 0, 3, 1), Rect::new(2, 0, 3, 1)],
        };

        assert_eq!(layout.hole_at((1, 0).into()), Some(0));
        assert_eq!(layout.hole_at((2, 0).into()), Some(1));
    }
}
