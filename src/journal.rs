// Journal - the gardener's running account of the game, written from the events Game sends

use crate::message_format::{
    GameEvent, PanelKind, PanelOps, PanelUpdate, RenderMessage, TextPanelOp,
};

use tokio::sync::mpsc;

#[derive(Debug)]
pub struct Journal {
    event_rx: mpsc::Receiver<GameEvent>,
    render_tx: mpsc::Sender<RenderMessage>,
}

impl Journal {
    pub fn new(
        event_rx: mpsc::Receiver<GameEvent>,
        render_tx: mpsc::Sender<RenderMessage>,
    ) -> Self {
        Self {
            event_rx,
            render_tx,
        }
    }

    // write up each event until Game or Renderer goes away
    pub async fn run(mut self) {
        while let Some(event) = self.event_rx.recv().await {
            let line = RenderMessage::Panel(PanelUpdate {
                target: PanelKind::Status,
                op: PanelOps::Text(TextPanelOp::Append(describe(&event) + "\n")),
            });
            if self.render_tx.send(line).await.is_err() {
                break;
            }
        }
    }
}

fn describe(event: &GameEvent) -> String {
    match event {
        GameEvent::LevelStarted { level } => format!("Level {level}"),
        GameEvent::MoleHit { name, damage, .. } => format!("{name} hit for {damage} damage!"),
        GameEvent::MoleWhacked { name } => format!("{name} whacked!"),
        GameEvent::MoleEscaped { name } => format!("{name} got away!"),
        GameEvent::Missed => String::from("Missed!"),
        GameEvent::Won => String::from("You win!"),
        GameEvent::Lost => String::from("You lose!"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn writes_a_line_per_event_until_the_game_ends() {
        let (event_tx, event_rx) = mpsc::channel(2);
        let (render_tx, mut render_rx) = mpsc::channel(2);
        for event in [
            GameEvent::LevelStarted { level: 1 },
            GameEvent::MoleHit {
                name: String::from("Ed"),
                damage: 50,
                hp_left: 50,
            },
        ] {
            event_tx.send(event).await.unwrap();
        }
        drop(event_tx);

        Journal::new(event_rx, render_tx).run().await;

        for expected in ["Level 1\n", "Ed hit for 50 damage!\n"] {
            match render_rx.recv().await {
                Some(RenderMessage::Panel(PanelUpdate {
                    target: PanelKind::Status,
                    op: PanelOps::Text(TextPanelOp::Append(line)),
                })) => assert_eq!(line, expected),
                other => panic!("expected a journal line, got {other:?}"),
            }
        }
        assert!(render_rx.recv().await.is_none());
    }
}
