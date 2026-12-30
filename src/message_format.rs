// Message formats for cross-task communication

use crate::animation::SPADE_ENTRY;
use crate::config::Difficulty;

use ratatui::layout::{Position, Rect};
use ratatui::style::Color;

use std::collections::VecDeque;
use std::mem::discriminant;
use std::time::Duration;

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
    // it ran out of pop-ups, and another has moved in; just going back down isn't an escape
    MoleEscaped {
        name: String,
    },
    Missed,       // the whacker came down on nothing
    LevelCleared, // with another to come, once the player is ready
    Won,
    Lost,
}

// where everything was last drawn, in screen cells, sent from Renderer -> Game
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardLayout {
    pub garden: Rect,                  // the Garden, inside its border
    pub holes: Vec<Rect>,              // in the same order as BoardSnapshot's holes
    pub saucepans: Vec<(usize, Rect)>, // the bases of any in view, which can stick out of their holes
    pub choices: Vec<Rect>, // the start card's difficulties, in the order of Difficulty::ALL
    pub overlay: Option<Overlay>, // the card that was up, as all this is out of date once it changes
}

impl BoardLayout {
    pub fn hole_at(&self, position: Position) -> Option<usize> {
        // saucepans are on top of everything, even the hole above
        let saucepan = self
            .saucepans
            .iter()
            .rfind(|(_, base)| base.contains(position));
        if let Some(&(hole, _)) = saucepan {
            return Some(hole);
        }
        // holes overlap on tiny screens, where the last one drawn is on top
        self.holes.iter().rposition(|area| area.contains(position))
    }

    pub fn choice_at(&self, position: Position) -> Option<Difficulty> {
        let mut choices = self.choices.iter().zip(Difficulty::ALL);
        choices
            .find(|(area, _)| area.contains(position))
            .map(|(_, difficulty)| difficulty)
    }
}

#[derive(Debug)]
// message to be passed between Game & Renderer
pub enum RenderMessage {
    Tick(Vec<RenderMessage>), // everything that changed in one tick of the game, to be drawn together
    Panel(PanelUpdate),
    Overlay(Option<Overlay>), // the card to show over the garden, or None to take it away
    Card(CardSnapshot),       // how that card looks now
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

// whether two overlays are the same kind of card, or both none, whatever is written or selected on them
pub fn is_same_card(a: Option<Overlay>, b: Option<Overlay>) -> bool {
    a.as_ref().map(discriminant) == b.as_ref().map(discriminant)
}

// how far a card has got with its animation
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardSnapshot {
    pub age: Duration,   // since it was shown, stopping once it has fully arrived
    pub idle_frame: u32, // of what it does after that, while it waits
    pub spade: f32,      // the difficulty the spade is over, or part of the way between two of them
    pub mole_heights: [f32; 3], // the moles standing for Difficulty::ALL, from 0.0 to 1.0
    pub whacked_for: Option<Duration>, // since the selected mole was whacked, to start the game
    pub mouse: Option<Position>, // where a click would land, if that matters
}

impl Default for CardSnapshot {
    fn default() -> Self {
        Self {
            age: Duration::ZERO,
            idle_frame: 0,
            spade: SPADE_ENTRY,
            mole_heights: [0.0; 3],
            whacked_for: None,
            mouse: None,
        }
    }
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
    pub tag: Option<TraceTag>, // only on traces
}

impl TextEntry {
    pub fn new(style: TextStyle, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style,
            tag: None,
        }
    }

    pub fn trace(tag: TraceTag, text: impl Into<String>) -> Self {
        Self {
            tag: Some(tag),
            ..Self::plain(text)
        }
    }

    pub fn plain(text: impl Into<String>) -> Self {
        Self::new(TextStyle::Plain, text)
    }

    pub fn thought(text: impl Into<String>) -> Self {
        Self::new(TextStyle::Thought, text)
    }
}

// when a trace was written and by which task, shown in front of it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceTag {
    pub time: String,
    pub task: &'static str,
    pub color: Color,
}

// what kind of writing an entry is; Renderer decides how each kind looks
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextStyle {
    Plain,
    Level,
    Hit,
    Whacked,
    Escaped,
    Won,
    Lost,
    Thought, // the gardener's own thoughts, set apart from what's happening in the game
}

#[derive(Debug, Clone, Default)]
// game board updates from Game -> Renderer
pub struct BoardSnapshot {
    pub holes: Vec<HoleSnapshot>,
    pub score: u32,
    pub escapes: u32,
    pub max_escapes: u32,
    pub points_per_whack: u32,
    pub whacker: Option<WhackerSnapshot>, // only while the mouse is in the Garden
    pub level: u32,
    pub whacks: u32, // so far in this level
    pub whacks_to_clear: u32,
}

#[derive(Debug, Clone, Default)]
// a hole's position on the board & how its mole looks
pub struct HoleSnapshot {
    pub pos_x: u16, // in half holes, so neighbors are 2 apart
    pub pos_y: u16,
    pub mole_height: f32, // 0.0 (hidden) to 1.0 (fully up)
    pub mole_look: MoleLook,
    pub flying_saucepan: Option<u32>, // the frame of its flight, if one's been knocked off here
    pub leaving: Option<u32>, // the frame of its flashing eyes & suitcase, if it's on its last pop-up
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
    InSaucepan, // wearing it, as a helmet
    // only on the start screen & cards
    Blinking,
    Asleep {
        frame: u32,
    },
    Smug,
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
#[derive(Debug, PartialEq, Eq)]
pub enum TextPanelOp {
    Append(TextEntry),
    ReplaceLast(TextEntry), // rewrite the newest entry, leaving the rest alone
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
