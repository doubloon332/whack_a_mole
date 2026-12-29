// Message formats for cross-task communication

use crate::config::Difficulty;

use ratatui::layout::{Position, Rect};

use std::collections::VecDeque;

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

// where everything was last drawn, in screen cells, sent from Renderer -> Game
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardLayout {
    pub garden: Rect,       // the Garden, inside its border
    pub holes: Vec<Rect>,   // in the same order as BoardSnapshot's holes
    pub choices: Vec<Rect>, // the start card's difficulties, in the order of Difficulty::ALL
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
    Overlay(Option<Overlay>), // the card to show over the garden, or None to take it away
    Resize,                   // the terminal changed size, so the screen needs a redraw
}

// a card shown over the garden while the game waits for the player
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    Start { selected: Difficulty },
    LevelCleared { level: u32 },
    Won { score: u32 },
    Lost { level: u32, score: u32 },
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
    Text(VecDeque<TextEntry>), // oldest first
    Board(BoardSnapshot),
}

// one piece of writing in a text panel, starting on its own line & wrapped to fit when drawn
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEntry {
    pub text: String,
    pub style: TextStyle,
}

impl TextEntry {
    pub fn new(style: TextStyle, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }

    pub fn plain(text: impl Into<String>) -> Self {
        Self::new(TextStyle::Plain, text)
    }

    pub fn thought(text: impl Into<String>) -> Self {
        Self::new(TextStyle::Thought, text)
    }
}

// what kind of writing an entry is; Renderer decides how each kind looks
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextStyle {
    Plain,
    Level,
    Hit,
    Whacked,
    Won,
    Lost,
    Thought, // the gardener's own thoughts, set apart from what's happening in the game
}

#[derive(Debug, Clone, Default)]
// game board updates from Game -> Renderer
pub struct BoardSnapshot {
    pub holes: Vec<HoleSnapshot>,
    pub level: u32,
    pub whacks: u32,
    pub whacks_to_clear: u32,
    pub score: u32,
    pub escapes: u32,
    pub max_escapes: u32,
    pub points_per_whack: u32,
    pub whacker: Option<WhackerSnapshot>, // only while the mouse is in the Garden
}

#[derive(Debug, Clone, Default)]
// a hole's position on the board & how its mole looks
pub struct HoleSnapshot {
    pub pos_x: u16,
    pub pos_y: u16,
    pub mole_height: f32, // 0.0 (hidden) to 1.0 (fully up)
    pub mole_look: MoleLook,
}

// how a mole is taking it
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MoleLook {
    #[default]
    Unhurt,
    Wincing, // just hit, but survived
    Injured, // hit a while ago
    Whacked {
        frame: u32,
    },
}

// the whacker, in screen cells
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WhackerSnapshot {
    pub mouse: Position,  // where a click would land
    pub target: Position, // what the whacker is held over, or has come down on
    pub lift: f32,        // 0.0 (on the ground) to 1.0 (raised), and a little over on the way up
    pub falling: bool,
    pub impact: Option<Impact>,
}

// sparks from a hit, or dust from a miss
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Impact {
    pub position: Position,
    pub hit: bool,
    pub frame: u32,
}

#[derive(Debug)]
pub enum PanelOps {
    Game(GamePanelOp),
    Text(TextPanelOp),
}

// operations to be performed on Status or Debug panel contents
#[derive(Debug)]
pub enum TextPanelOp {
    Append(TextEntry),
    Replace(TextEntry),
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
            ..BoardLayout::default()
        };

        assert_eq!(layout.hole_at((1, 0).into()), Some(0));
        assert_eq!(layout.hole_at((2, 0).into()), Some(1));
    }
}
