use super::super::table::TICK;
use super::*;
use crate::message_format::GameEvent::*;
use rules::*;

#[tokio::test]
async fn replay_tells_the_same_story_twice() {
    async fn opening(seed: u64) -> Story {
        let mut story = Story::default();
        play(seed, &mut story, Some(Duration::from_secs(8)))
            .await
            .unwrap();
        story
    }
    let story = opening(3).await;
    assert_eq!(story, opening(3).await);
    assert_ne!(story, opening(8).await);
    assert!(story.lines.iter().any(|s| s.contains("Level 1")));
}

#[test]
fn many_events_cannot_push_the_action_that_caused_them_out_of_the_story() {
    let mut story = Story::default();
    story.resize(80, 24);
    for i in 0..HISTORY {
        story.remember(format!("Click {i}"));
    }
    story.events(
        &vec![Missed; HISTORY + 1],
        &BoardSnapshot::default(),
        Difficulty::Medium,
    );
    let report = story.report(
        7,
        Finding::BrokenRule(BrokenRule {
            seed: 7,
            rule: "Wrong target",
            detail: "A miss".into(),
        }),
    );
    assert!(report.contains("80x24") && report.contains("Wrong target"));
    assert!(
        report.contains("Click 0")
            && report
                .lines()
                .any(|s| s.contains("Click 7") && s.contains("Missed"))
    );
}

#[tokio::test]
async fn a_choice_is_predicted_before_the_card_changes() {
    let table = Table::new(1, 80, 24).await;
    let mut rules = Rules::default();
    let at = middle(table.layout().choices[0]);
    let expected = rules.expect(&table, Input::Click(at, 1));
    let wrong = Some(Overlay::Start {
        selected: Difficulty::Hard,
    });
    assert!(
        rules
            .check(&[], table.board(), wrong, TICK, &expected)
            .is_err()
    );
}

#[tokio::test]
async fn health_armour_and_stage_length_come_from_the_level() {
    let mut table = Table::new(1, 80, 24).await;
    table.press(KeyCode::Char('3'));
    table.press(KeyCode::Enter);
    while table.overlay().is_some() {
        table.tick().await;
    }
    let mut rules = Rules::default();
    rules.start(Difficulty::Hard, 1);
    let mut moles = table.moles().to_vec();
    let now = table.elapsed();
    rules.check_moles(&moles, &[], now).unwrap();
    moles[0].name.push('!');
    assert!(rules.clone().check_moles(&moles, &[], now).is_err());
    moles[0] = table.moles()[0].clone();
    moles[0].hp /= 2;
    assert!(rules.clone().check_moles(&moles, &[], now).is_err());
    moles[0] = table.moles()[0].clone();
    moles[0].has_saucepan = false;
    assert!(rules.clone().check_moles(&moles, &[], now).is_err());
    moles[0] = table.moles()[0].clone();
    assert!(rules.check_moles(&moles, &[], now + LEVEL_LIMIT).is_err());
}

#[tokio::test]
async fn a_mole_escapes_once_after_its_last_pop_up_and_is_replaced() {
    use crate::mole::MoleStage::*;
    let table = Table::new(1, 80, 24).await;
    let mut rules = Rules::default();
    rules.start(Difficulty::Medium, 1);
    let mut moles = table.moles().to_vec();
    let mut now = table.elapsed();
    let escaped = |name: &str| MoleEscaped { name: name.into() };
    let (old, other) = (moles[0].name.clone(), moles[1].name.clone());
    rules.check_moles(&moles, &[], now).unwrap();

    let pop_ups = GameConfig::for_level(Difficulty::Medium, 1).pop_ups_per_mole;
    for left in (0..pop_ups).rev() {
        for stage in [Rising, Up, Sinking] {
            now += TICK;
            moles[0].stage = stage;
            moles[0].leaving = (left > 0).then_some(0);
            assert!(rules.clone().check_moles(&moles, &[], now).is_err());
            moles[0].leaving = (left == 0).then_some(0);
            rules.check_moles(&moles, &[], now).unwrap();
        }
        now += TICK;
        moles[0].stage = Down;
        moles[0].leaving = None;
        if left > 0 {
            let too_soon = [escaped(&old)];
            assert!(rules.clone().check_moles(&moles, &too_soon, now).is_err());
            rules.check_moles(&moles, &[], now).unwrap();
        }
    }

    let stayed = [escaped(&old)];
    assert!(rules.clone().check_moles(&moles, &stayed, now).is_err());
    moles[0].name = "New".into();
    for events in [
        vec![],
        vec![escaped(&other)],
        vec![escaped(&old), escaped(&old)],
    ] {
        assert!(rules.clone().check_moles(&moles, &events, now).is_err());
    }
    rules.check_moles(&moles, &[escaped(&old)], now).unwrap();
}

#[tokio::test]
async fn actual_cells_show_a_hole_and_only_a_raised_mole() {
    let mut table = Table::new(1, 80, 24).await;
    table.press(KeyCode::Enter);
    while table.overlay().is_some() {
        table.tick().await;
    }
    let empty = table.buffer().clone();
    let down = table.board().clone();
    let mut layout = table.layout().clone();
    check_cells(&down, &layout, &empty).unwrap();
    layout.holes[0].y += 1;
    assert!(check_cells(&down, &layout, &empty).is_err());
    while !table.moles().iter().any(|m| m.height == 1.0) {
        table.tick().await;
    }
    check_cells(table.board(), &table.layout(), table.buffer()).unwrap();
    assert!(check_cells(table.board(), &table.layout(), &empty).is_err());
    assert!(check_cells(&down, &table.layout(), table.buffer()).is_err());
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
fn missing_loss_reports_the_escape_limit() {
    let mut rules = Rules::default();
    rules.start(Difficulty::Medium, 1);
    let limit = GameConfig::for_level(Difficulty::Medium, 1).max_escapes;
    let events = vec![MoleEscaped { name: "A".into() }; limit as usize];
    let (_, message) = rules
        .check(
            &events,
            &BoardSnapshot::default(),
            None,
            TICK,
            &Expected::default(),
        )
        .unwrap_err();
    assert!(
        message.contains("loss") && message.contains(&limit.to_string()),
        "{message}"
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
        rules
            .clone()
            .check(events, board, card, time, &Expected::default())
    };
    let now = Duration::ZERO;
    assert!(check(&[LevelStarted { level: 2 }], &board, None, now).is_err());
    rules
        .check(
            &[LevelStarted { level: 1 }],
            &board,
            None,
            now,
            &Expected::default(),
        )
        .unwrap();
    let check = |events: &[GameEvent], board: &BoardSnapshot, card, time| {
        rules
            .clone()
            .check(events, board, card, time, &Expected::default())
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
                &Expected::default()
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
                &Expected::default(),
            )
            .unwrap();
    }
    while !table.moles().iter().any(|m| m.height > 0.0) {
        table.tick().await;
    }
    let mole = table.moles().iter().find(|m| m.height > 0.0).unwrap();
    let at = middle(table.layout().holes[mole.hole_index]);
    let expected = rules.expect(&table, Input::Click(at, 10));
    assert!(matches!(expected.clicks.last(),Some(MoleWhacked{name}) if name==&mole.name));
    assert!(
        rules
            .clone()
            .check(&[hit], table.board(), None, table.elapsed(), &expected)
            .is_err()
    );
    for _ in 0..10 {
        table.click(at);
    }
    let events = table.tick().await;
    rules
        .check(&events, table.board(), None, table.elapsed(), &expected)
        .unwrap();
    assert!(rules.expect(&table, Input::Click(at, 1)).clicks.is_empty());
    let mut board = table.board().clone();
    board.score = 0;
    assert!(
        rules
            .check(&[], &board, None, table.elapsed(), &Expected::default())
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
        check_board_and_layout(board, moles, layout, Rect::new(0, 0, 80, 24))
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
