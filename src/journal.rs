// Journal - the gardener's running account of the game, written from the events Game sends,
// with his own thoughts in between

use crate::message_format::{
    GameEvent, PanelKind, PanelOps, PanelUpdate, RenderMessage, TextEntry, TextPanelOp, TextStyle,
};
use crate::thoughts::{Thoughts, decline, rating, thought_gap};

use tokio::sync::mpsc;
use tokio::time::sleep_until;

use std::time::{Duration, Instant};

const SONG_LINE_GAP: Duration = Duration::from_secs(2);
const WINNING_SONG: &[&str] = &[
    "Oh, the man at the tip wears a lovely hi-vis,",
    "And he knows, to the inch, where the cardboard skip is.",
    "A pie is a dinner, a flan is a guess,",
    "A trifle's a sponge in a state of distress.",
    "You can't rush a crumpet, you can't trust a prune,",
    "And gravy is soup that's been called up too soon.",
    "Oh, the tip shuts at four and it's starting to rain,",
    "There's a fridge in the boot, and it's saying my name.",
];

// the last entry, once the moles have won
const LOST_ENTRY: &str = "The lawn's theirs. So is the shed. Last night they were in the kitchen, \
    putting the chairs in rows. This morning there was one cup of tea made, and it wasn't for me. \
    I've handed over the keys. I'm in the hole now. It's dry, mostly.";

#[derive(Debug)]
pub struct Journal {
    event_rx: mpsc::Receiver<GameEvent>,
    render_tx: mpsc::Sender<RenderMessage>,
    level: u32,
    level_started_at: Instant,
    next_thought_at: Option<Instant>,
    wait_left: Option<Duration>, // for the next thought, while he's quiet between levels
    song: &'static [&'static str], // lines still to sing
    thoughts: Thoughts,
    newest_hit: Option<HitLine>, // only while it's the newest line
}

// who was hit, and for how much so far
#[derive(Debug)]
struct HitLine {
    name: String,
    damage: u32,
}

impl Journal {
    pub fn new(
        event_rx: mpsc::Receiver<GameEvent>,
        render_tx: mpsc::Sender<RenderMessage>,
    ) -> Self {
        Self {
            event_rx,
            render_tx,
            level: 1,
            level_started_at: Instant::now(),
            next_thought_at: None,
            wait_left: None,
            song: &[],
            thoughts: Thoughts::default(),
            newest_hit: None,
        }
    }

    // write up each event, & any thoughts in between, until Game or Renderer goes away
    pub async fn run(mut self) {
        loop {
            let thought_at = self.next_thought_at;
            let ops = tokio::select! {
                // A queued restart cancels even a song line due on this tick.
                biased;
                event = self.event_rx.recv() => match event {
                    Some(event) => self.receive(&event, Instant::now()),
                    None => return,
                },
                // the time is worked out even when there's no thought to wait for
                _ = sleep_until(thought_at.unwrap_or_else(Instant::now).into()),
                    if thought_at.is_some() =>
                {
                    Vec::from_iter(self.think(Instant::now()).map(TextPanelOp::Append))
                }
            };
            for op in ops {
                if self.send(op).await.is_err() {
                    return;
                }
            }
        }
    }

    fn receive(&mut self, event: &GameEvent, now: Instant) -> Vec<TextPanelOp> {
        let ops = self.write_up(event, now);
        self.trace_event(event, ops.len(), now);
        ops
    }

    // what run() would have done by now, for tests that keep their own time
    #[cfg(test)]
    pub async fn catch_up(&mut self, now: Instant) {
        let mut ops = vec![];
        while let Ok(event) = self.event_rx.try_recv() {
            ops.extend(self.receive(&event, now));
        }
        ops.extend(self.think(now).map(TextPanelOp::Append));
        for op in ops {
            self.send(op).await.unwrap();
        }
    }

    async fn send(&self, op: TextPanelOp) -> Result<(), mpsc::error::SendError<RenderMessage>> {
        self.render_tx
            .send(RenderMessage::Panel(PanelUpdate {
                target: PanelKind::Status,
                op: PanelOps::Text(op),
            }))
            .await
    }

    // Say what arrived, how many more are queuing behind it, and what he'll do next. Hits and
    // misses come too often for the Debug panel, so they're only in the log file.
    fn trace_event(&self, event: &GameEvent, lines: usize, now: Instant) {
        let waiting = self.event_rx.len();
        let name = match event {
            GameEvent::MoleHit { .. } | GameEvent::Missed => {
                tracing::debug!(?event, state = "received", waiting, lines);
                return;
            }
            GameEvent::LevelStarted { .. } => "LevelStarted",
            GameEvent::MoleWhacked { .. } => "MoleWhacked",
            GameEvent::MoleEscaped { .. } => "MoleEscaped",
            GameEvent::LevelCleared => "LevelCleared",
            GameEvent::Won => "Won",
            GameEvent::Lost => "Lost",
        };
        tracing::info!(event = name, state = "received", waiting, lines);

        match event {
            GameEvent::LevelStarted { .. } => tracing::info!(
                next_thought_in_s = self.seconds_to_next(now),
                decline = self.decline(now),
            ),
            GameEvent::LevelCleared => tracing::info!(
                wait_left_s = self.wait_left.map(|wait| wait.as_secs_f64()),
                "Thoughts paused until the next level"
            ),
            GameEvent::Won | GameEvent::Lost => self.trace_song(now),
            _ => {}
        }
    }

    // how much of the winning song is left, or that there's nothing more to come
    fn trace_song(&self, now: Instant) {
        if self.next_thought_at.is_some() {
            tracing::info!(
                lines_left = self.song.len(),
                next_in_s = self.seconds_to_next(now),
                "Singing"
            );
        } else {
            tracing::info!("No more thoughts until the next game");
        }
    }

    fn seconds_to_next(&self, now: Instant) -> Option<f64> {
        self.next_thought_at
            .map(|due| due.saturating_duration_since(now).as_secs_f64())
    }

    // what to write about an event, which can also start or stop his thoughts
    fn write_up(&mut self, event: &GameEvent, now: Instant) -> Vec<TextPanelOp> {
        let mut ops = Vec::from_iter(self.write_line(event));
        match event {
            GameEvent::LevelStarted { level } => {
                if !self.song.is_empty() {
                    self.song = &[];
                    self.next_thought_at = None;
                }
                self.level = *level;
                self.level_started_at = now;
                // keep any thought already on its way, or short levels would keep putting it off
                let wait = self.wait_left.take().unwrap_or_else(thought_gap);
                self.next_thought_at.get_or_insert(now + wait);
            }
            GameEvent::LevelCleared => {
                self.wait_left = self
                    .next_thought_at
                    .take()
                    .map(|due| due.saturating_duration_since(now));
            }
            GameEvent::Won => {
                self.song = WINNING_SONG;
                self.next_thought_at = Some(now + SONG_LINE_GAP);
            }
            GameEvent::Lost => {
                self.next_thought_at = None;
                ops.push(TextPanelOp::Append(TextEntry::thought(LOST_ENTRY)));
            }
            _ => {}
        }
        ops
    }

    // the line for an event, if it's worth one; hits in a row on one mole share theirs
    fn write_line(&mut self, event: &GameEvent) -> Option<TextPanelOp> {
        let entry = describe(event)?;
        let last_hit = self.newest_hit.take();
        let GameEvent::MoleHit { name, damage, .. } = event else {
            return Some(TextPanelOp::Append(entry));
        };
        let earlier = last_hit.filter(|hit| hit.name == *name);
        let total = damage + earlier.as_ref().map_or(0, |hit| hit.damage);
        self.newest_hit = Some(HitLine {
            name: name.clone(),
            damage: total,
        });
        Some(if earlier.is_some() {
            TextPanelOp::ReplaceLast(describe_hit(name, total))
        } else {
            TextPanelOp::Append(entry)
        })
    }

    // his next thought, if it's due
    fn think(&mut self, now: Instant) -> Option<TextEntry> {
        if self.next_thought_at.is_none_or(|due| now < due) {
            return None;
        }
        self.newest_hit = None;
        if let Some((&line, rest)) = self.song.split_first() {
            self.song = rest;
            self.next_thought_at = (!rest.is_empty()).then_some(now + SONG_LINE_GAP);
            self.trace_song(now);
            return Some(TextEntry::thought(line));
        }
        self.next_thought_at = Some(now + thought_gap());
        let decline = self.decline(now);
        let thought = self.thoughts.next(decline)?;
        tracing::info!(
            rated = rating(thought),
            decline,
            next_in_s = self.seconds_to_next(now),
            "Picked a thought"
        );
        Some(TextEntry::thought(thought))
    }

    // how far gone he is right now
    fn decline(&self, now: Instant) -> f32 {
        decline(
            self.level,
            now.saturating_duration_since(self.level_started_at),
        )
    }
}

// the short line for an event, or None if it isn't worth writing down
fn describe(event: &GameEvent) -> Option<TextEntry> {
    let (style, line) = match event {
        GameEvent::LevelStarted { level } => (TextStyle::Level, format!("Level {level}")),
        GameEvent::MoleHit { name, damage, .. } => return Some(describe_hit(name, *damage)),
        GameEvent::MoleWhacked { name } => (TextStyle::Whacked, format!("{name} whacked!")),
        GameEvent::MoleEscaped { name } => (TextStyle::Escaped, format!("{name} escaped!")),
        GameEvent::Missed => return None, // too many of these, they drown out the rest
        GameEvent::LevelCleared => return None, // the card says so
        GameEvent::Won => (TextStyle::Won, String::from("You win!")),
        GameEvent::Lost => (TextStyle::Lost, String::from("You lose!")),
    };
    Some(TextEntry::new(style, line))
}

fn describe_hit(name: &str, damage: u32) -> TextEntry {
    TextEntry::new(TextStyle::Hit, format!("{name} hit for {damage} damage!"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tracing_layer::testing::Listener;
    use tokio::time::timeout;

    // a journal whose channels aren't used
    fn new_journal() -> Journal {
        let (_, event_rx) = mpsc::channel(1);
        let (render_tx, _) = mpsc::channel(1);
        Journal::new(event_rx, render_tx)
    }

    async fn next_entry(render_rx: &mut mpsc::Receiver<RenderMessage>) -> TextEntry {
        match render_rx.recv().await {
            Some(RenderMessage::Panel(PanelUpdate {
                target: PanelKind::Status,
                op: PanelOps::Text(TextPanelOp::Append(entry)),
            })) => entry,
            other => panic!("expected a journal entry, got {other:?}"),
        }
    }

    fn hit(name: &str) -> GameEvent {
        GameEvent::MoleHit {
            name: name.into(),
            damage: 50,
            hp_left: 50,
        }
    }

    fn hit_entry(text: &str) -> TextEntry {
        TextEntry::new(TextStyle::Hit, text)
    }

    #[test]
    fn hits_in_a_row_on_one_mole_are_added_up_on_one_line() {
        let now = Instant::now();
        let mut journal = new_journal();

        let first = journal.write_up(&hit("Pip"), now);
        assert_eq!(
            first,
            [TextPanelOp::Append(hit_entry("Pip hit for 50 damage!"))]
        );
        // these aren't written up, so the hit is still the newest line
        journal.write_up(&GameEvent::Missed, now);
        for total in ["100", "150"] {
            let text = format!("Pip hit for {total} damage!");
            assert_eq!(
                journal.write_up(&hit("Pip"), now),
                [TextPanelOp::ReplaceLast(hit_entry(&text))]
            );
        }
    }

    #[test]
    fn a_hit_is_never_added_to_a_line_that_is_not_the_newest() {
        let now = Instant::now();
        let interruptions: [fn(&mut Journal, Instant); 3] = [
            |journal, now| {
                journal.write_up(&hit("Dot"), now);
            },
            |journal, now| {
                let name = "Pip".into();
                journal.write_up(&GameEvent::MoleWhacked { name }, now);
            },
            |journal, now| {
                journal.next_thought_at = Some(now);
                assert!(journal.think(now).is_some());
            },
        ];
        for interrupt in interruptions {
            let mut journal = new_journal();
            journal.write_up(&hit("Pip"), now);
            interrupt(&mut journal, now);

            assert_eq!(
                journal.write_up(&hit("Pip"), now),
                [TextPanelOp::Append(hit_entry("Pip hit for 50 damage!"))]
            );
        }
    }

    #[test]
    fn he_is_quiet_between_levels_then_carries_on_with_the_wait_that_was_left() {
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let mut journal = new_journal();
        journal.write_up(&GameEvent::LevelStarted { level: 1 }, start);
        let due = journal.next_thought_at.unwrap();

        let cleared = due - second;
        assert_eq!(journal.write_up(&GameEvent::LevelCleared, cleared), []);
        assert_eq!(journal.next_thought_at, None);
        assert_eq!(journal.think(cleared + second * 3600), None);

        let restart = cleared + second * 3600;
        journal.write_up(&GameEvent::LevelStarted { level: 2 }, restart);
        assert_eq!(journal.next_thought_at, Some(restart + second));
    }

    #[test]
    fn misses_are_not_written_up() {
        let entries = new_journal().write_up(&GameEvent::Missed, Instant::now());

        assert_eq!(entries, []);
    }

    #[test]
    fn other_events_get_one_plain_line() {
        let name = || String::from("Gerald");
        for (event, style, expected) in [
            (
                GameEvent::LevelStarted { level: 3 },
                TextStyle::Level,
                "Level 3",
            ),
            (
                GameEvent::MoleHit {
                    name: name(),
                    damage: 50,
                    hp_left: 50,
                },
                TextStyle::Hit,
                "Gerald hit for 50 damage!",
            ),
            (
                GameEvent::MoleWhacked { name: name() },
                TextStyle::Whacked,
                "Gerald whacked!",
            ),
            (
                GameEvent::MoleEscaped { name: name() },
                TextStyle::Escaped,
                "Gerald escaped!",
            ),
            (GameEvent::Won, TextStyle::Won, "You win!"),
        ] {
            let entries = new_journal().write_up(&event, Instant::now());

            let entry = TextEntry::new(style, expected);
            assert_eq!(entries, [TextPanelOp::Append(entry)]);
        }
    }

    #[test]
    fn the_song_replaces_thoughts_until_the_next_game() {
        let mut journal = new_journal();
        let mut now = Instant::now();
        journal.write_up(&GameEvent::LevelStarted { level: 5 }, now);
        journal.write_up(&GameEvent::Won, now);
        for line in [
            "Oh, the man at the tip wears a lovely hi-vis,",
            "And he knows, to the inch, where the cardboard skip is.",
            "A pie is a dinner, a flan is a guess,",
            "A trifle's a sponge in a state of distress.",
            "You can't rush a crumpet, you can't trust a prune,",
            "And gravy is soup that's been called up too soon.",
            "Oh, the tip shuts at four and it's starting to rain,",
            "There's a fridge in the boot, and it's saying my name.",
        ] {
            now += Duration::from_secs(2);
            assert_eq!(journal.think(now - Duration::from_millis(1)), None);
            assert_eq!(journal.think(now), Some(TextEntry::thought(line)));
        }
        assert_eq!(journal.think(now + Duration::from_secs(60)), None);
    }

    #[test]
    fn a_new_game_interrupts_the_song() {
        let mut journal = new_journal();
        let now = Instant::now();
        journal.write_up(&GameEvent::Won, now);
        assert!(journal.think(now + Duration::from_secs(2)).is_some());
        journal.write_up(
            &GameEvent::LevelStarted { level: 1 },
            now + Duration::from_secs(3),
        );
        assert_eq!(journal.think(now + Duration::from_secs(4)), None);
        let later = journal.think(now + Duration::from_secs(20)).unwrap();
        assert!(!WINNING_SONG.contains(&later.text.as_str()));
    }

    #[tokio::test]
    async fn a_waiting_restart_takes_priority_over_a_due_song_line() {
        let (event_tx, event_rx) = mpsc::channel(1);
        let (render_tx, mut render_rx) = mpsc::channel(2);
        let mut journal = Journal::new(event_rx, render_tx);
        journal.write_up(&GameEvent::Won, Instant::now() - SONG_LINE_GAP * 2);
        event_tx
            .send(GameEvent::LevelStarted { level: 1 })
            .await
            .unwrap();
        drop(event_tx);

        journal.run().await;

        assert_eq!(next_entry(&mut render_rx).await.text, "Level 1");
        assert!(render_rx.recv().await.is_none());
    }

    #[test]
    fn losing_adds_his_last_entry() {
        let entries = new_journal().write_up(&GameEvent::Lost, Instant::now());

        assert_eq!(
            entries,
            [
                TextEntry::new(TextStyle::Lost, "You lose!"),
                TextEntry::new(TextStyle::Thought, LOST_ENTRY)
            ]
            .map(TextPanelOp::Append)
        );
    }

    #[test]
    fn he_has_a_thought_each_time_one_is_due_but_not_before() {
        let start = Instant::now();
        let mut journal = new_journal();
        assert_eq!(journal.next_thought_at, None, "no level has started");
        journal.write_up(&GameEvent::LevelStarted { level: 1 }, start);

        let mut previous = start;
        for _ in 0..5 {
            let due = journal.next_thought_at.unwrap();
            assert!(due > previous);
            assert_eq!(journal.think(due - Duration::from_millis(1)), None);

            let thought = journal.think(due).unwrap();

            assert_eq!(thought.style, TextStyle::Thought);
            assert_eq!(journal.think(due), None, "one thought at a time");
            previous = due;
        }
    }

    #[test]
    fn events_do_not_change_when_the_next_thought_is_due() {
        let start = Instant::now();
        let mut journal = new_journal();
        journal.write_up(&GameEvent::LevelStarted { level: 1 }, start);
        let due = journal.next_thought_at;
        assert!(due.is_some());

        let later = start + Duration::from_secs(1);
        journal.write_up(&GameEvent::Missed, later);
        // short levels mustn't keep putting it off
        journal.write_up(&GameEvent::LevelStarted { level: 2 }, later);

        assert_eq!(journal.next_thought_at, due);
    }

    #[test]
    fn his_decline_follows_the_level_and_the_time_spent_in_it() {
        let start = Instant::now();
        let minute = Duration::from_secs(60);
        let mut journal = new_journal();

        journal.write_up(&GameEvent::LevelStarted { level: 1 }, start);
        assert_eq!(journal.decline(start + minute), decline(1, minute));

        journal.write_up(&GameEvent::LevelStarted { level: 4 }, start + minute);
        assert_eq!(journal.decline(start + minute), decline(4, Duration::ZERO));
    }

    #[test]
    fn he_stops_thinking_once_the_game_is_over_until_the_next_one() {
        for ending in [GameEvent::Won, GameEvent::Lost] {
            let start = Instant::now();
            let much_later = start + Duration::from_secs(3600);
            let mut journal = new_journal();
            journal.write_up(&GameEvent::LevelStarted { level: 1 }, start);
            assert!(journal.next_thought_at.is_some());

            journal.write_up(&ending, start);
            journal.write_up(&GameEvent::Missed, start); // a late event changes nothing
            if ending == GameEvent::Won {
                for i in 1..=WINNING_SONG.len() {
                    journal.think(start + SONG_LINE_GAP * i as u32);
                }
            }
            assert_eq!(journal.think(much_later), None);

            journal.write_up(&GameEvent::LevelStarted { level: 1 }, start);
            assert!(journal.think(much_later).is_some());
        }
    }

    #[tokio::test]
    async fn writes_a_line_per_event_until_the_game_ends() {
        let (event_tx, event_rx) = mpsc::channel(2);
        let (render_tx, mut render_rx) = mpsc::channel(2);
        for event in [GameEvent::LevelStarted { level: 1 }, GameEvent::Won] {
            event_tx.send(event).await.unwrap();
        }
        drop(event_tx);

        Journal::new(event_rx, render_tx).run().await;

        for expected in ["Level 1", "You win!"] {
            assert_eq!(next_entry(&mut render_rx).await.text, expected);
        }
        assert!(render_rx.recv().await.is_none());
    }

    // what's traced while a journal reads events that are all waiting for it
    async fn traces_of(events: &[GameEvent]) -> Vec<String> {
        let (event_tx, event_rx) = mpsc::channel(10);
        let (render_tx, _render_rx) = mpsc::channel(100);
        for event in events {
            event_tx.send(event.clone()).await.unwrap();
        }
        drop(event_tx);
        let mut listener = Listener::new();
        Journal::new(event_rx, render_tx).run().await;
        listener.lines()
    }

    #[tokio::test]
    async fn messages_are_traced_with_how_many_are_waiting_and_what_he_does_next() {
        let name = || String::from("Pip");
        let lines = traces_of(&[
            hit("Pip"),
            GameEvent::Missed,
            GameEvent::MoleWhacked { name: name() },
            GameEvent::MoleEscaped { name: name() },
            GameEvent::Won,
            GameEvent::Lost,
        ])
        .await;

        assert_eq!(
            lines,
            [
                "JOURNAL MoleWhacked received, 3 waiting → 1 line for Renderer",
                "JOURNAL MoleEscaped received, 2 waiting → 1 line for Renderer",
                "JOURNAL Won received, 1 waiting → 1 line for Renderer",
                "JOURNAL Singing, 8 lines left, next in 2.0s",
                "JOURNAL Lost received, 0 waiting → 2 lines for Renderer",
                "JOURNAL No more thoughts until the next game",
            ]
        );

        let level = GameEvent::LevelStarted { level: 1 };
        let lines = traces_of(&[level, GameEvent::LevelCleared]).await;
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(
            lines[1].starts_with("JOURNAL Next thought in "),
            "{lines:?}"
        );
        assert!(lines[1].ends_with("s, decline 2.0"), "{lines:?}");
        assert_eq!(
            lines[2],
            "JOURNAL LevelCleared received, 0 waiting → 0 lines for Renderer"
        );
        let paused = "JOURNAL Thoughts paused until the next level, wait left ";
        assert!(lines[3].starts_with(paused), "{lines:?}");
    }

    #[test]
    fn a_thought_is_traced_with_why_it_was_picked() {
        let now = Instant::now();
        let mut journal = new_journal();
        journal.write_up(&GameEvent::LevelStarted { level: 5 }, now);
        journal.next_thought_at = Some(now);
        let mut listener = Listener::new();

        let thought = journal.think(now).unwrap();

        let lines = listener.lines();
        assert_eq!(lines.len(), 1);
        let rating = rating(&thought.text).unwrap();
        let start = format!("JOURNAL Picked a thought, rated {rating}, decline 10.0, next in ");
        assert!(lines[0].starts_with(&start), "{lines:?}");

        journal.write_up(&GameEvent::Won, now);
        listener.lines();
        for _ in WINNING_SONG {
            journal.think(journal.next_thought_at.unwrap());
        }
        let lines = listener.lines();
        assert_eq!(lines[0], "JOURNAL Singing, 7 lines left, next in 2.0s");
        assert_eq!(lines[6], "JOURNAL Singing, 1 line left, next in 2.0s");
        assert_eq!(lines[7], "JOURNAL No more thoughts until the next game");
    }

    #[tokio::test]
    async fn writes_a_thought_when_one_is_due_without_waiting_for_an_event() {
        let (_event_tx, event_rx) = mpsc::channel(1);
        let (render_tx, mut render_rx) = mpsc::channel(1);
        let mut journal = Journal::new(event_rx, render_tx);
        journal.next_thought_at = Some(Instant::now());

        tokio::spawn(journal.run());

        let entry = timeout(Duration::from_secs(1), next_entry(&mut render_rx)).await;
        assert_eq!(entry.unwrap().style, TextStyle::Thought);
    }
}
