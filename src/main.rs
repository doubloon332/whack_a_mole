// whack_a_mole - exploring async programming via the popular mole smashing pastime

mod animation;
mod card;
mod config;
mod game;
mod game_board;
mod game_display;
mod hole;
mod journal;
mod message_format;
mod mole;
mod overlay_display;
mod playtest;
mod renderer;
mod scenery;
mod thoughts;
mod tracing_layer;
mod whacker;
mod whacker_display;
mod white_flag;

use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tracing_appender;
use tracing_subscriber::prelude::*;

use chrono::Local;

use std::env;
use std::io;
use std::time::Instant;

use game::Game;
use journal::Journal;
use message_format::BoardLayout;
use renderer::Renderer;
use tracing_layer::TracingLayer;

const DISPLAY_CHANNEL_CAPACITY: usize = 32;
const EVENT_CHANNEL_CAPACITY: usize = 32;
const LOG_PATH: &str = "logs/";
const LOG_FILENAME: &str = "mole_trace.log";

#[tokio::main]
// return type is an Error sink that can accept almost all errors from deeper in the code
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // bots need neither a terminal nor a log
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "playtest") {
        return playtest::run(args.get(1).map(String::as_str)).await;
    }

    // set up tracing
    // for sending traces to the debug panel
    let (trace_debug_tx, trace_debug_rx) = mpsc::unbounded_channel();
    let tracing_layer = TracingLayer::new(trace_debug_tx).with_filter(TracingLayer::filter());

    // The log file gets everything, even each move of the mouse, so a thread of its own does the writing
    // and no task has to wait for the disk. The guard writes whatever's left at the end of main().
    let log_file = tracing_appender::rolling::never(LOG_PATH, LOG_FILENAME);
    let (log_writer, _log_guard) = tracing_appender::non_blocking(log_file);

    // construct a subscriber registry to allow for layers (top level, debug panel output)
    let fmt_layer = tracing_subscriber::fmt::layer()
        .pretty()
        .with_ansi(false)
        .with_file(true)
        .with_line_number(true)
        .with_thread_ids(true)
        .with_writer(log_writer);

    tracing_subscriber::registry()
        .with(fmt_layer)
        .with(tracing_layer)
        .init(); // make this the global default

    tracing::info!(
        "Started tracing with logging to {}",
        [LOG_PATH, LOG_FILENAME].concat()
    );

    tracing::info!("*********** New Whack A Mole game run started ***********",);

    // set up async channels
    let (game_tx, renderer_rx) = mpsc::channel(DISPLAY_CHANNEL_CAPACITY);
    // what's happening in the game, for the Journal to write about
    let (event_tx, event_rx) = mpsc::channel(EVENT_CHANNEL_CAPACITY);
    // only the latest hole positions matter, for working out what the mouse is over
    let (layout_tx, layout_rx) = watch::channel(BoardLayout::default());
    // dedicated channel for signaling shutdown
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    let journal = Journal::new(event_rx, game_tx.clone());
    let now = Instant::now();
    let rng = rand::make_rng();
    let mut game = Game::new(game_tx, event_tx, layout_rx, shutdown_tx, now, rng);
    game.init(now);
    tracing::info!(
        "Initialized game with {} moles and {} holes",
        game.num_moles,
        game.num_holes
    );

    let renderer = Renderer::new(renderer_rx, trace_debug_rx, layout_tx, shutdown_rx);

    let mut tasks = JoinSet::new();
    tasks.spawn(game.run());
    tracing::info!("Spawned game task");
    tasks.spawn(async {
        journal.run().await;
        Ok(())
    });
    tracing::info!("Spawned journal task");
    tasks.spawn(renderer.run());
    tracing::info!("Spawned renderer task");

    wait_for_all(tasks).await;

    Ok(())
}

// wait for every task to finish; if one fails, stop the rest so that Renderer resets the terminal
async fn wait_for_all(mut tasks: JoinSet<io::Result<()>>) {
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(Ok(())) => {}
            Err(e) if e.is_cancelled() => {} // stopped below
            Ok(Err(e)) => {
                tracing::error!("Stopping the game, a task failed: {e}");
                tasks.abort_all();
            }
            Err(e) => {
                tracing::error!("Stopping the game, a task panicked: {e}");
                tasks.abort_all();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::pending;
    use std::time::Duration;
    use tokio::time::timeout;

    #[tokio::test]
    async fn one_failed_task_stops_the_others() {
        for panics in [true, false] {
            let mut tasks = JoinSet::new();
            tasks.spawn(pending());
            tasks.spawn(async move {
                if panics {
                    panic!("this panic is part of the test");
                }
                Err(io::Error::other("this error is part of the test"))
            });

            let stopped = timeout(Duration::from_millis(100), wait_for_all(tasks)).await;

            assert!(stopped.is_ok(), "panics: {panics}");
        }
    }
}
