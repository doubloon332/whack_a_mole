# Working on whack_a_mole

A Whac-a-Mole game for the terminal, in Rust with ratatui, crossterm and tokio.

## Architecture

Independent structs run as their own tokio tasks and pass messages to each other. **Keep this
pattern.** It's a priority, though not at the expense of sensible decisions. Don't share state
between tasks with locks.

| From | To | Message | Channel |
|---|---|---|---|
| Game | Renderer | `RenderMessage`: what to show | bounded mpsc |
| Game | Journal | `GameEvent`: what happened | bounded mpsc |
| Journal | Renderer | `RenderMessage`: text for the Journal panel | clone of Game's sender |
| Renderer | Game | `BoardLayout`: where the Garden and its holes were drawn | watch (only the latest matters) |
| TracingLayer | Renderer | `RenderMessage`: a line for the Debug panel, tagged with its time and task | unbounded mpsc |
| Game | Renderer | shutdown | watch |
| Play test bots | Report | `Finding`: a finished game or a broken rule | bounded mpsc |

- `game.rs`: rules, input and the 16ms game clock. Messages are buffered and sent on each tick. Only
  `Game::run` reads the real clock, and everything random comes from one seeded generator, so a play
  test can simulate a game and play it again exactly. Keep it that way.
- `mole.rs`: one mole's stages and timing. The Game passes in the time; moles never read the clock. An
  escape is a mole going back down after its last pop-up without being whacked; it carries a suitcase
  that flashes along with its eyes throughout that one, and then the Game puts a new mole in its hole.
- `whacker.rs`: where the whacker is and how far through a swing. It's only for show; the Game
  decides hits at the click.
- `whacker_display.rs`: draws the whacker (Bob's spade), the aiming mark, and sparks or dust.
- `animation.rs`: every timing and color for the whacker, the moles' reactions and the cards.
- `journal.rs`: turns game events into Journal text. `PanelKind::Status` is the Journal panel.
- `thoughts.rs`: what's on Bob the gardener's mind, how far gone he is, and the settings for both.
- `renderer.rs`: panels and the terminal. Draws only when there's something new.
- `game_display.rs`: draws the garden. The only code that knows where holes are on screen.
- `overlay_display.rs`: draws the start screen and the cards shown while the game waits for the
  player. `Game::overlay` is the only record of which is up; the moles only move while there isn't one.
- `white_flag.rs`: how the last mole waves its flag on the winning card, and drawing it.
- `card.rs`: how far a card has got with its animation. Like the whacker, it's only for show.
- `scenery.rs`: signs, lettering, flowers and soil for the cards.
- `config.rs`: difficulties, levels, garden shapes, moles, HP, damage, escapes and mole timings. Don't
  hard-code these anywhere else.
- `tracing_layer.rs`: turns traces into the Debug panel's lines. `PANEL_SOURCES` at the top sets what
  reaches the panel, and each task's color. See Tracing below.
- `playtest/`: bots that play the real game on a simulated clock, run with
  `cargo run --release -- playtest`. `hunters.rs` looks for bugs, `players.rs` measures how hard the game
  is, `table.rs` is what they play on, and `report.rs` sums up what they found.
- `main.rs`: starts the tasks. If one fails, it stops the rest so the terminal is always reset.
- `message_format.rs`: all message types. Other work depends on these, so say so if you change one.

The Renderer must never wait on Game or Journal, or the bounded channels could deadlock.

## Tracing

The Debug panel is a running story of what the tasks decide and why, and what they tell each other.
Everything traced also goes to `logs/mole_trace.log`, which never drops a line: if its backlog is full,
the tasks wait for the disk.

- `info!` is for what's worth a line while playing, `debug!` for details and setup, and `trace!` for
  anything as frequent as mouse moves. Only `info!` and above reach the panel, from the modules listed
  in `PANEL_SOURCES`.
- Give values as fields, not inside the message: `phrase()` in `tracing_layer.rs` decides how each one
  reads. End a field's name with `_s` or `_ms` to show its unit. A span's fields start every line traced
  inside it, as in `Click 24,8 → …`.
- Only trace what was measured or decided right there, and keep lines within 62 characters, which is
  what fits an 80x24 terminal.
- Every line makes the Renderer draw again, so never trace each tick or draw. The Renderer counts them
  in `Health` and sums up about once a second, giving the time it really covers, unless nothing has
  happened but a card moving. `queue ≤ 3` is the most messages that can have been waiting for it.
- Tracing must never change the game. Work out values inside the macro, so they cost nothing when nobody
  is listening, as in a play test.
- To test what reaches the panel, use `tracing_layer::testing::Listener`.

## Code style

- Idiomatic, readable Rust comes first. A small diff is a bonus.
- Stick to the task. Mention unrelated problems instead of fixing them.
- Short `//` comments explaining why, in the style of the existing code.
- No new dependencies without asking.

## Testing

- Write the test first and watch it fail.
- Test behaviour, including the drawn output, using ratatui's `TestBackend`.
- Pass times in rather than sleeping.
- `cargo test` and `cargo fmt --check` must pass. Don't add new `cargo clippy` warnings.
- Run each cargo command on its own, without pipes, redirection or other commands joined on. They
  run inside the agent's sandbox, so they don't need approval.
- The garden must work on an 80x24 terminal with 5 to 25 holes.
- Don't commit `logs/` or `target/`.
