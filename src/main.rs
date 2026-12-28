// whack_a_mole - exploring async programming via the popular mole smashing pastime

mod config;
mod game;
mod game_board;
mod game_display;
mod hole;
mod journal;
mod message_format;
mod mole;
mod renderer;
mod tracing_layer;
mod whacker;

use tokio::sync::{mpsc, watch};
use tracing_appender;
use tracing_subscriber::prelude::*;

use chrono::Local;

use config::GameConfig;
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
    // set up tracing
    // for sending traces to the debug panel
    let (trace_debug_tx, trace_debug_rx) = mpsc::unbounded_channel();
    let tracing_layer = TracingLayer::new(trace_debug_tx);

    // construct a subscriber registry to allow for layers (top level, debug panel output)
    let fmt_layer = tracing_subscriber::fmt::layer()
        .pretty()
        .with_ansi(false)
        .with_file(true)
        .with_line_number(true)
        .with_thread_ids(true)
        .with_target(false)
        .with_writer(tracing_appender::rolling::never(LOG_PATH, LOG_FILENAME));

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
    let mut game = Game::new(
        GameConfig::default(),
        game_tx,
        event_tx,
        layout_rx,
        shutdown_tx,
    );
    game.init();
    tracing::info!(
        "Initialized game with {} moles and {} holes",
        game.num_moles,
        game.num_holes
    );

    let renderer = Renderer::new(renderer_rx, trace_debug_rx, layout_tx, shutdown_rx);

    let game_task = tokio::spawn(game.run());
    tracing::info!("Spawned game task");
    let journal_task = tokio::spawn(journal.run());
    tracing::info!("Spawned journal task");
    let renderer_task = tokio::spawn(renderer.run());
    tracing::info!("Spawned renderer task");

    let (game_res, journal_res, renderer_res) =
        tokio::join!(game_task, journal_task, renderer_task);

    if let Err(e) = game_res {
        tracing::error!("Tokio task for Game failed: {e:?}");
    }
    if let Err(e) = journal_res {
        tracing::error!("Tokio task for Journal failed: {e:?}");
    }
    if let Err(e) = renderer_res {
        tracing::error!("Tokio task for Renderer failed: {e:?}");
    }

    Ok(())
}
