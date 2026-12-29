use super::super::table::TICK;
use super::*;
use crate::message_format::GameEvent::*;
use rules::*;

#[tokio::test]
async fn replay_tells_the_same_story_twice() {
    let story = replay(7).await;
    assert!(story.contains("Level 1") && story.contains('x'), "{story}");
    assert_eq!(story, replay(7).await);
    assert!(story.matches("Level 1").count() == 2 && story.contains("No broken rules"));
    assert!(story.lines().next().unwrap().len() < 120);
}

#[tokio::test]
async fn shutdown_without_a_quit_key_breaks_the_hunt() {
    let mut table = Table::new(1, 80, 24).await;
    table.press(KeyCode::Char('q'));
    assert!(check_running(&table).is_err());
}

#[tokio::test]
async fn a_panicking_game_still_has_one_finding() {
    let result = guarded(42, async { panic!("bad draw") }).await;
    assert!(
        matches!(result, Finding::BrokenRule(b) if b.seed == 42 && b.detail.contains("bad draw"))
    );
}

#[test]
fn counters_follow_events_even_between_levels() {
    let mut rules = Rules::default();
    let mut board = BoardSnapshot {
        level: 1,
        ..Default::default()
    };
    let config = GameConfig::for_level(Difficulty::Medium, 1);
    board.max_escapes = config.max_escapes;
    board.points_per_whack = config.points_per_whack;
    board.whacks_to_clear = config.whacks_to_clear;
    board
        .holes
        .resize(config.num_moles as usize, Default::default());
    let check = |events: &[GameEvent], board: &BoardSnapshot, card, time| {
        rules.clone().check(events, board, card, time, false, &[])
    };
    let now = Duration::ZERO;
    assert!(check(&[LevelStarted { level: 2 }], &board, None, now).is_err());
    rules
        .check(&[LevelStarted { level: 1 }], &board, None, now, false, &[])
        .unwrap();
    let check = |events: &[GameEvent], board: &BoardSnapshot, card, time| {
        rules.clone().check(events, board, card, time, false, &[])
    };
    assert!(check(&[LevelStarted { level: 1 }], &board, None, now).is_err());
    assert!(check(&[MoleEscaped { name: "A".into() }], &board, None, now).is_err());
    assert!(check(&[MoleWhacked { name: "A".into() }], &board, None, now).is_err());
    assert!(check(&[Won], &board, Some(Overlay::Won { score: 0 }), now).is_err());
    assert!(
        check(
            &[Lost],
            &board,
            Some(Overlay::Lost { level: 1, score: 0 }),
            now
        )
        .is_err()
    );
    assert!(
        check(
            &[LevelCleared],
            &board,
            Some(Overlay::LevelCleared { level: 1 }),
            now
        )
        .is_err()
    );
    assert!(check(&[], &board, Some(Overlay::Won { score: 0 }), now).is_err());
    assert!(check(&[], &board, None, LEVEL_LIMIT + TICK).is_err());
    board.score = 1;
    assert!(check(&[], &board, None, now).is_err());
    board.score = 0;
    board.escapes = 1;
    assert!(check(&[], &board, None, now).is_err());
    board.escapes = 0;
    board.whacks = 1;
    assert!(check(&[], &board, None, now).is_err());
    board.whacks = 0;
    board.max_escapes += 1;
    assert!(check(&[], &board, None, now).is_err());
}

#[tokio::test]
async fn a_click_must_match_what_was_drawn() {
    let mut table = Table::new(1, 80, 24).await;
    let mut rules = Rules::default();
    let hit = MoleHit {
        name: "wrong".into(),
        damage: 1,
        hp_left: 0,
    };
    assert!(
        rules
            .check(
                std::slice::from_ref(&hit),
                table.board(),
                table.overlay(),
                TICK,
                false,
                &[]
            )
            .is_err()
    );
    table.press(KeyCode::Enter);
    while table.overlay().is_some() {
        let events = table.tick().await;
        rules
            .check(
                &events,
                table.board(),
                table.overlay(),
                table.elapsed(),
                false,
                &[],
            )
            .unwrap();
    }
    while !table.moles().iter().any(|m| m.height > 0.0) {
        table.tick().await;
    }
    let mole = table.moles().iter().find(|m| m.height > 0.0).unwrap();
    let at = middle(table.layout().holes[mole.hole_index]);
    let expected = expected_clicks(
        &table,
        at,
        10,
        &GameConfig::for_level(Difficulty::Medium, 1),
    );
    assert!(matches!(expected.last(),Some(MoleWhacked{name}) if name==&mole.name));
    assert!(
        rules
            .clone()
            .check(
                &[hit],
                table.board(),
                None,
                table.elapsed(),
                false,
                &expected
            )
            .is_err()
    );
    for _ in 0..10 {
        table.click(at);
    }
    let events = table.tick().await;
    rules
        .check(
            &events,
            table.board(),
            None,
            table.elapsed(),
            false,
            &expected,
        )
        .unwrap();
    assert!(expected_clicks(&table, at, 1, &GameConfig::default()).is_empty());
    let mut board = table.board().clone();
    board.score = 0;
    assert!(
        rules
            .check(&[], &board, None, table.elapsed(), false, &[])
            .is_err()
    );
}

#[tokio::test]
async fn bad_names_holes_and_drawing_are_caught() {
    let table = Table::new(1, 80, 24).await;
    let mut moles = table.moles().to_vec();
    let board = table.board();
    let mut layout = table.layout().clone();
    let check = |moles: &[crate::mole::Mole], layout: &BoardLayout| {
        check_draw(
            board,
            moles,
            layout,
            table.overlay(),
            Rect::new(0, 0, 80, 24),
        )
    };
    check(&moles, &layout).unwrap();
    let mut missing = layout.clone();
    missing.holes.pop();
    assert!(check(&moles, &missing).is_err());
    let mut invalid = layout.clone();
    invalid.saucepans.push((moles.len(), Rect::new(1, 1, 1, 1)));
    assert!(check(&moles, &invalid).is_err());
    moles[0].name = moles[1].name.clone();
    assert!(check(&moles, &layout).is_err());
    moles[0] = table.moles()[0].clone();
    moles[0].hole_index = moles[1].hole_index;
    assert!(check(&moles, &layout).is_err());
    moles[0] = table.moles()[0].clone();
    moles[0].height = 1.0;
    assert!(check(&moles, &layout).is_err());
    layout.holes[0].x = 80;
    assert!(check(table.moles(), &layout).is_err());
    layout = table.layout().clone();
    layout.choices[0].y = 24;
    assert!(check(table.moles(), &layout).is_err());
    layout = table.layout().clone();
    layout.saucepans.push((0, Rect::new(80, 0, 1, 1)));
    assert!(check(table.moles(), &layout).is_err());
}
