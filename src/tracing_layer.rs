// TracingLayer - turns traces into lines for the Debug panel, a running story of what the tasks decide
// and tell each other. Every trace goes to the log file, but only some of them come here.

use crate::message_format::{
    PanelKind, PanelOps, PanelUpdate, RenderMessage, TextEntry, TextPanelOp, TraceTag,
};

use ratatui::style::Color;
use tokio::sync::mpsc;
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::{Event, Metadata, Subscriber, span};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

use chrono::Local;

use std::fmt;

// ---- Settings: what reaches the Debug panel, and its colors ----

// Levels, from least to most: OFF, ERROR, WARN, INFO, DEBUG, TRACE.
// INFO is what's worth a line while playing. DEBUG adds details, such as every stage of every mole and
// every message to the Journal. TRACE adds every move of the mouse.
const PANEL_SOURCES: [Source; 4] = [
    Source {
        target: "whack_a_mole::game",
        name: "GAME",
        color: Color::LightGreen,
        level: LevelFilter::INFO,
    },
    Source {
        target: "whack_a_mole::mole",
        name: "MOLE",
        color: Color::Indexed(179),
        level: LevelFilter::INFO,
    },
    Source {
        target: "whack_a_mole::journal",
        name: "JOURNAL",
        color: Color::LightMagenta,
        level: LevelFilter::INFO,
    },
    Source {
        target: "whack_a_mole::renderer",
        name: "RENDERER",
        color: Color::LightCyan,
        level: LevelFilter::INFO,
    },
];

// seconds & milliseconds, to see what follows from what; the log file has the full time
const TIME_FORMAT: &str = "%S%.3f";

// ---- How traces become lines ----

// a part of the program whose traces are shown
struct Source {
    target: &'static str, // tracing's name for where a trace comes from, by default its module
    name: &'static str,
    color: Color,
    level: LevelFilter,
}

impl Source {
    // targets are matched by how they start, the same way as in Targets
    fn of(metadata: &Metadata) -> Option<&'static Self> {
        PANEL_SOURCES
            .iter()
            .find(|source| metadata.target().starts_with(source.target))
    }
}

pub struct TracingLayer {
    trace_tx: mpsc::UnboundedSender<RenderMessage>,
}

impl TracingLayer {
    pub fn new(trace_tx: mpsc::UnboundedSender<RenderMessage>) -> Self {
        Self { trace_tx }
    }

    // lets through only what the settings say, for use with Layer::with_filter()
    pub fn filter() -> Targets {
        let levels = PANEL_SOURCES.iter().map(|s| (s.target, s.level));
        Targets::new().with_targets(levels)
    }
}

impl<S> Layer<S> for TracingLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    // a span's fields are only given once, so keep its words for everything that happens inside it
    fn on_new_span(&self, attributes: &span::Attributes<'_>, id: &span::Id, ctx: Context<'_, S>) {
        let mut words = Words(attributes.metadata().name().into());
        attributes.record(&mut words);
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(words);
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let Some(source) = Source::of(event.metadata()) else {
            return;
        };
        let mut parts = vec![];
        for span in ctx.event_scope(event).into_iter().flatten() {
            if let Some(Words(words)) = span.extensions().get() {
                parts.push(words.clone());
            }
        }
        parts.reverse(); // the outermost span comes first
        let mut words = Words::default();
        event.record(&mut words);
        parts.push(words.0);

        let tag = TraceTag {
            time: Local::now().format(TIME_FORMAT).to_string(),
            task: source.name,
            color: source.color,
        };
        let entry = TextEntry::trace(tag, capitalized(&parts.join(" → ")));
        // there's nobody to tell once the Renderer has gone
        let _ = self.trace_tx.send(RenderMessage::Panel(PanelUpdate {
            target: PanelKind::Debug,
            op: PanelOps::Text(TextPanelOp::Append(entry)),
        }));
    }
}

// the fields of a trace, in words; tracing "visits" them one by one, with the message first
#[derive(Default)]
struct Words(String);

impl Words {
    fn add(&mut self, field: &Field, value: String) {
        let (gap, words) = phrase(field.name(), value);
        if self.0.ends_with(':') {
            self.0.push(' ');
        } else if !self.0.is_empty() {
            self.0.push_str(gap);
        }
        self.0.push_str(&words);
    }
}

impl Visit for Words {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.add(field, format!("{value:?}"));
    }

    // without the quotes
    fn record_str(&mut self, field: &Field, value: &str) {
        self.add(field, value.into());
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.add(field, format!("{value:.1}"));
    }
}

// How a field reads, and what goes between it and the words before it. Anything that isn't listed here
// is shown as its name and value.
fn phrase(field: &str, value: String) -> (&'static str, String) {
    match field {
        "message" | "mole" | "event" | "difficulty" => (", ", value),
        "column" | "from" | "stage" | "state" => (" ", value),
        "row" => (",", value),
        "to" | "result" => (" → ", value),
        "hole" => (" → ", format!("hole {value}")),
        "lines" => (" → ", format!("{} for Renderer", amount(field, &value))),
        "hp_left" => (", ", format!("{value} HP left")),
        "untouched" if value == "true" => (", ", "untouched".into()),
        "untouched" => (", ", "hit but not whacked".into()),
        "last_s" => (", ", format!("last {value}s:")),
        "longest_queue" => (", ", format!("queue ≤ {value}")),
        "draws" | "messages" | "moles" | "holes" | "escapes" | "escapes_allowed"
        | "escapes_left" | "to_whack" | "waiting" | "lines_left" => (", ", amount(field, &value)),
        _ => (", ", measurement(field, &value)),
    }
}

// "3 draws" or "1 draw"
fn amount(field: &str, value: &str) -> String {
    let (noun, rest) = field.split_once('_').unwrap_or((field, ""));
    let noun = match value {
        "1" => noun.strip_suffix('s').unwrap_or(noun),
        _ => noun,
    };
    format!("{value} {noun} {}", spaced(rest)).trim_end().into()
}

// "level 3", or "up for 2.1s" if the field's name ends with its unit
fn measurement(field: &str, value: &str) -> String {
    for unit in ["ms", "s"] {
        if let Some(name) = field.strip_suffix(unit).and_then(|f| f.strip_suffix('_')) {
            return format!("{} {value}{unit}", spaced(name));
        }
    }
    format!("{} {value}", spaced(field))
}

fn spaced(field: &str) -> String {
    field.replace('_', " ")
}

fn capitalized(line: &str) -> String {
    let mut chars = line.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

// for any test that wants to know what reaches the panel
#[cfg(test)]
pub mod testing {
    use super::*;
    use std::sync::OnceLock;
    use tracing::Dispatch;
    use tracing::subscriber::{DefaultGuard, NoSubscriber, set_default};
    use tracing_subscriber::prelude::*;

    // listens to everything traced on this thread, until it's dropped
    pub struct Listener {
        pub trace_rx: mpsc::UnboundedReceiver<RenderMessage>,
        _guard: DefaultGuard,
    }

    impl Listener {
        pub fn new() -> Self {
            // While there's only one subscriber, tracing lets whichever thread reaches a trace first
            // decide for good whether anyone's interested in it. That could be another test, with
            // nobody listening. A second subscriber makes it ask them all.
            static SECOND: OnceLock<Dispatch> = OnceLock::new();
            SECOND.get_or_init(|| Dispatch::new(NoSubscriber::default()));

            let (trace_tx, trace_rx) = mpsc::unbounded_channel();
            let layer = TracingLayer::new(trace_tx).with_filter(TracingLayer::filter());
            Self {
                trace_rx,
                _guard: set_default(tracing_subscriber::registry().with(layer)),
            }
        }

        // what's reached the panel since the last time, as "TASK words", without the times
        pub fn lines(&mut self) -> Vec<String> {
            let mut lines = vec![];
            while let Ok(message) = self.trace_rx.try_recv() {
                lines.push(line(&message));
            }
            lines
        }
    }

    pub fn line(message: &RenderMessage) -> String {
        match message {
            RenderMessage::Panel(PanelUpdate {
                target: PanelKind::Debug,
                op: PanelOps::Text(TextPanelOp::Append(entry)),
            }) => {
                let task = entry.tag.as_ref().map_or("?", |tag| tag.task);
                format!("{task} {}", entry.text)
            }
            other => panic!("expected a trace, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{Listener, line};
    use super::*;
    use crate::game::{GAME_TICK_DURATION_IN_MILLIS, Game};
    use crate::journal::Journal;
    use crate::message_format::{BoardLayout, Overlay};
    use crate::renderer::{Health, Screen, send_layout};
    use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use rand::SeedableRng;
    use rand::rngs::SmallRng;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::collections::HashSet;
    use std::time::{Duration, Instant};
    use tokio::sync::watch;

    const TICK: Duration = Duration::from_millis(GAME_TICK_DURATION_IN_MILLIS);
    const TICKS_PER_SECOND: u32 = 1000 / GAME_TICK_DURATION_IN_MILLIS as u32;

    #[test]
    fn the_fields_of_a_trace_make_up_its_line() {
        let mut listener = Listener::new();

        tracing::info!(target: "whack_a_mole::mole", mole = "Diana", from = "Up", to = "Sinking",
            up_for_s = 2.1234, untouched = true);
        tracing::info!(target: "whack_a_mole::renderer", last_s = 1.02, draws = 1, slowest_ms = 1.84,
            longest_queue = 2);
        tracing::info!(target: "whack_a_mole::game", some_new_field = 3, "Something new");

        assert_eq!(
            listener.lines(),
            [
                "MOLE Diana Up → Sinking, up for 2.1s, untouched",
                "RENDERER Last 1.0s: 1 draw, slowest 1.8ms, queue ≤ 2",
                "GAME Something new, some new field 3",
            ]
        );
    }

    #[test]
    fn a_line_starts_with_the_spans_it_happened_in() {
        let mut listener = Listener::new();
        {
            let _click = tracing::info_span!(target: "whack_a_mole::game", "Click", column = 24,
                row = 8)
            .entered();
            tracing::info!(target: "whack_a_mole::game", hole = 4, result = "missed");
        }
        tracing::info!(target: "whack_a_mole::game", "afterwards");

        assert_eq!(
            listener.lines(),
            ["GAME Click 24,8 → hole 4 → missed", "GAME Afterwards"]
        );
    }

    #[test]
    fn details_and_setup_stay_out_of_the_panel() {
        let mut listener = Listener::new();

        for source in &PANEL_SOURCES {
            assert_eq!(source.level, LevelFilter::INFO, "{}", source.name);
        }
        tracing::debug!(target: "whack_a_mole::game", "a detail");
        tracing::trace!(target: "whack_a_mole::game", "the mouse moved");
        tracing::info!(target: "whack_a_mole", "setting up");
        tracing::info!(target: "somebody_elses_crate", "hello");

        assert_eq!(listener.lines(), [""; 0]);
    }

    // a real game, Journal & drawing on a simulated clock, with somebody reading the Debug panel
    struct Play {
        game: Game,
        journal: Journal,
        screen: Screen,
        health: Health,
        terminal: Terminal<TestBackend>,
        now: Instant,
        ticks: u32,
        render_rx: mpsc::Receiver<RenderMessage>,
        layout_tx: watch::Sender<BoardLayout>,
        listener: Listener,
    }

    impl Play {
        fn new() -> Self {
            let listener = Listener::new();
            let (render_tx, render_rx) = mpsc::channel(100);
            let (event_tx, event_rx) = mpsc::channel(100);
            let (layout_tx, layout_rx) = watch::channel(BoardLayout::default());
            let (shutdown_tx, _) = watch::channel(false);
            let now = Instant::now();
            let rng = SmallRng::seed_from_u64(1);
            let journal = Journal::new(event_rx, render_tx.clone());
            let mut game = Game::new(render_tx, event_tx, layout_rx, shutdown_tx, now, rng);
            game.init(now);
            Self {
                game,
                journal,
                screen: Screen::new(),
                health: Health::new(now),
                terminal: Terminal::new(TestBackend::new(80, 24)).unwrap(),
                now,
                ticks: 0,
                render_rx,
                layout_tx,
                listener,
            }
        }

        // one tick of the game, drawn as the Renderer would, returning the new lines
        async fn tick(&mut self) -> Vec<String> {
            self.now += TICK;
            self.ticks += 1;
            self.game.tick(self.now).await.unwrap();
            self.journal.catch_up(self.now).await;
            while let Ok(message) = self.render_rx.try_recv() {
                self.health.received(&message, &self.render_rx);
                self.screen.apply(message);
            }
            if self.ticks.is_multiple_of(TICKS_PER_SECOND) {
                self.health.report(self.now, &self.render_rx);
            }
            let mut lines = vec![];
            while let Ok(message) = self.listener.trace_rx.try_recv() {
                lines.push(line(&message));
                self.screen.apply(message);
            }
            if self.screen.needs_draw() {
                let layout = self.screen.draw(&mut self.terminal).unwrap();
                send_layout(&self.layout_tx, layout);
                self.health.drew(Duration::from_millis(1));
            }
            lines
        }

        async fn seconds(&mut self, seconds: u32) -> Vec<String> {
            let mut lines = vec![];
            for _ in 0..seconds * TICKS_PER_SECOND {
                lines.extend(self.tick().await);
            }
            lines
        }

        fn press(&mut self, key: KeyCode) {
            self.game.handle_event(Event::Key(key.into()), self.now);
        }

        fn mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) {
            let event = MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            };
            self.game.handle_event(Event::Mouse(event), self.now);
        }

        // click on a mole that's all the way up, if there is one
        fn whack(&mut self) {
            let board = self.screen.board().unwrap();
            let up = board.holes.iter().position(|hole| hole.mole_height == 1.0);
            if let Some(hole) = up {
                let area = self.layout_tx.borrow().holes[hole];
                let (column, row) = (area.x + area.width / 2, area.y + area.height / 2);
                self.mouse(MouseEventKind::Down(MouseButton::Left), column, row);
            }
        }

        // what's in the Debug panel, inside its border
        fn panel(&self) -> Vec<String> {
            let screen = self.terminal.backend().to_string();
            let lines = screen.lines().skip_while(|line| !line.contains("Debug"));
            lines
                .skip(1)
                .take_while(|line| !line.contains('╰'))
                .map(|line| line.trim_matches(['"', '│']).trim_end().to_string())
                .filter(|line| !line.is_empty()) // before there's much to say
                .collect()
        }
    }

    #[tokio::test]
    async fn busy_play_is_readable() {
        let mut play = Play::new();
        play.press(KeyCode::Enter);
        play.seconds(1).await;
        let mut lines = vec![];
        let mut seconds = 0.0;
        while !matches!(play.screen.overlay(), Some(Overlay::LevelCleared { .. })) {
            // a couple of clicks a second
            if play.ticks.is_multiple_of(TICKS_PER_SECOND / 2) {
                play.whack();
            }
            // nobody holds a mouse still
            play.mouse(MouseEventKind::Moved, 5 + play.ticks as u16 % 20, 5);
            lines.extend(play.tick().await);
            seconds += TICK.as_secs_f32();

            // every row is the start of a line, so none has had to wrap
            for row in play.panel() {
                assert!(
                    PANEL_SOURCES.iter().any(|source| row.contains(source.name)),
                    "{row}"
                );
            }
        }
        lines.extend(play.seconds(2).await);

        let count = |task: &str| lines.iter().filter(|line| line.starts_with(task)).count() as f32;
        assert!(count("MOLE") <= seconds * 1.5, "{lines:#?}");
        assert!(lines.len() as f32 <= seconds * 5.0, "{lines:#?}");
        for words in [
            "→ hit, 50 HP left",
            "→ whacked",
            "Level 1 cleared → show card, moles paused",
            "MoleWhacked received",
            "Thoughts paused until the next level",
            "New card drawn, layout sent to Game",
            "Last 1.0s:",
        ] {
            assert!(lines.iter().any(|line| line.contains(words)), "no {words}");
        }

        // and then nobody has anything to say until the player moves on
        assert_eq!(play.seconds(30).await, [""; 0]);
    }

    #[tokio::test]
    async fn a_game_waiting_behind_a_card_has_nothing_to_say() {
        let mut play = Play::new();
        play.seconds(2).await;
        for _ in 0..2 {
            // the card still moves, and so might the mouse
            play.mouse(MouseEventKind::Moved, 1, 1);
            assert_eq!(play.seconds(30).await, [""; 0]);
            play.mouse(MouseEventKind::Moved, 2, 1);
        }
    }

    #[tokio::test]
    async fn reporting_on_a_busy_second_causes_one_draw_and_then_silence() {
        let mut play = Play::new();
        play.seconds(2).await;
        // nothing more from the Game, not even its card
        play.health
            .received(&RenderMessage::Resize, &play.render_rx);
        play.health.report(play.now, &play.render_rx);
        let mut lines = 0;
        let mut draws = 0;
        for _ in 0..10 {
            while let Ok(message) = play.listener.trace_rx.try_recv() {
                play.screen.apply(message);
                lines += 1;
            }
            if play.screen.needs_draw() {
                let layout = play.screen.draw(&mut play.terminal).unwrap();
                send_layout(&play.layout_tx, layout);
                play.health.drew(TICK);
                draws += 1;
            }
            play.health.report(play.now, &play.render_rx);
        }

        assert_eq!((lines, draws), (1, 1));
    }

    #[test]
    fn the_longest_lines_fit_the_smallest_terminal() {
        let mut listener = Listener::new();
        {
            let _click = tracing::info_span!(target: "whack_a_mole::game", "Click", column = 46,
                row = 14)
            .entered();
            tracing::info!(target: "whack_a_mole::game", hole = 12, mole = "Christopher",
                stage = "Sinking", result = "hit", hp_left = 100);
            tracing::info!(target: "whack_a_mole::game", hole = 12,
                result = "ignored, it's just been whacked");
            tracing::info!(target: "whack_a_mole::game",
                "ignored, Renderer hasn't drawn this screen yet");
        }
        tracing::info!(target: "whack_a_mole::game", level = 5, state = "started", moles = 12,
            to_whack = 35, escapes_allowed = 50);
        tracing::info!(target: "whack_a_mole::mole", mole = "Christopher", from = "Up",
            to = "Sinking", up_for_s = 12.34, untouched = false);
        tracing::info!(target: "whack_a_mole::journal", rated = 10, decline = 10.0,
            next_in_s = 13.94, "Picked a thought");
        tracing::info!(target: "whack_a_mole::journal", waiting = 10, lines = 1,
            "LevelStarted received");
        // a full queue and a slow draw, in an ordinary second and after a long hold-up
        for last_s in [1.0, 10.0] {
            tracing::info!(target: "whack_a_mole::renderer", last_s, draws = 59, slowest_ms = 100.0,
                messages = 65, longest_queue = 32);
        }

        let mut screen = Screen::new();
        let mut count = 0;
        while let Ok(message) = listener.trace_rx.try_recv() {
            screen.apply(message);
            count += 1;
        }
        // tall enough to see them all, but as narrow as is supported
        let mut terminal = Terminal::new(TestBackend::new(80, 60)).unwrap();
        screen.draw(&mut terminal).unwrap();

        let text = terminal.backend().to_string();
        let rows = text.lines().skip_while(|line| !line.contains("Debug"));
        let written = rows
            .skip(1)
            .take_while(|row| !row.contains('╰'))
            .filter(|row| !row.trim_matches(['"', '│', ' ']).is_empty())
            .count();
        assert_eq!(written, count, "{text}");
    }

    #[test]
    fn each_task_has_its_name_in_its_own_color() {
        let mut listener = Listener::new();
        tracing::info!(target: "whack_a_mole::game", "one");
        tracing::info!(target: "whack_a_mole::mole", "two");
        tracing::info!(target: "whack_a_mole::journal", "three");
        tracing::info!(target: "whack_a_mole::renderer", "four");
        let mut screen = Screen::new();
        while let Ok(message) = listener.trace_rx.try_recv() {
            screen.apply(message);
        }
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        screen.draw(&mut terminal).unwrap();

        let buffer = terminal.backend().buffer();
        let mut colors = HashSet::new();
        for (y, source) in (17..).zip(&PANEL_SOURCES) {
            let row: String = (1..79).map(|x| buffer[(x, y)].symbol()).collect();
            // seconds & milliseconds, then the task
            assert_eq!(row.find(source.name), Some(7), "{row}");
            assert!(row[..6].chars().all(|c| c.is_ascii_digit() || c == '.'));
            assert_eq!(buffer[(8, y)].fg, source.color);
            assert_ne!(buffer[(17, y)].fg, source.color, "only the name");
            colors.insert(source.color);
        }
        assert_eq!(colors.len(), PANEL_SOURCES.len());
    }
}
