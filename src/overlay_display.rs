// draws the card shown over the garden while the game is waiting for the player

use crate::config::Difficulty;
use crate::message_format::Overlay;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

const CARD_WIDTH: u16 = 30;

// draw a card in the middle of an area, returning where each difficulty was drawn, in the order of
// Difficulty::ALL, or nothing for a card without a choice to make
pub fn render(frame: &mut Frame, area: Rect, overlay: &Overlay) -> Vec<Rect> {
    let lines: Vec<Line> = match overlay {
        Overlay::Start { selected } => Difficulty::ALL
            .iter()
            .map(|difficulty| {
                let style = if difficulty == selected {
                    Style::default().reversed()
                } else {
                    Style::default()
                };
                Line::styled(difficulty.name(), style)
            })
            .collect(),
        Overlay::LevelCleared { level } => vec![Line::from(format!("Level {level} cleared"))],
        Overlay::Won { score } => vec![Line::from(format!("You win! Score {score}"))],
        Overlay::Lost { level, score } => {
            vec![Line::from(format!("Lost on level {level}. Score {score}"))]
        }
    };

    let height = lines.len() as u16 + 2;
    let card = area.centered(Constraint::Length(CARD_WIDTH), Constraint::Length(height));
    let block = Block::bordered();
    let inside = block.inner(card);
    frame.render_widget(Clear, card);
    frame.render_widget(Paragraph::new(lines).centered().block(block), card);

    match overlay {
        Overlay::Start { .. } => Layout::vertical(Difficulty::ALL.map(|_| Constraint::Length(1)))
            .split(inside)
            .to_vec(),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn every_difficulty_is_drawn_where_it_says_it_is() {
        let mut terminal = Terminal::new(TestBackend::new(48, 16)).unwrap();
        let mut choices = vec![];
        let overlay = Overlay::Start {
            selected: Difficulty::Medium,
        };

        terminal
            .draw(|frame| choices = render(frame, frame.area(), &overlay))
            .unwrap();

        assert_eq!(choices.len(), Difficulty::ALL.len());
        for (area, difficulty) in choices.iter().zip(Difficulty::ALL) {
            let text: String = area
                .positions()
                .map(|position| terminal.backend().buffer()[position].symbol())
                .collect();
            assert!(text.contains(difficulty.name()), "{text}");
        }
    }
}
