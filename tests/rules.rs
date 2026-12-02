//! Scenario tests against the public core API.

use tetris::game::{Game, Input, Phase};

fn lowest_row(game: &Game) -> i32 {
    game.view()
        .active
        .expect("active piece")
        .cells
        .iter()
        .map(|&(_, y)| y)
        .min()
        .unwrap()
}

/// A fixed script of inputs, one slice per tick.
fn script(tick: usize) -> Vec<Input> {
    match tick % 7 {
        0 => vec![Input::Left],
        1 => vec![Input::RotateCw, Input::SoftDrop],
        2 => vec![],
        3 => vec![Input::Right, Input::Right],
        4 => vec![Input::RotateCcw],
        5 => vec![Input::HardDrop],
        _ => vec![Input::SoftDrop],
    }
}

#[test]
fn a_new_game_starts_clean() {
    let game = Game::new(7, 1);
    let view = game.view();
    assert_eq!(view.phase, Phase::Playing);
    assert_eq!((view.score, view.lines, view.level), (0, 0, 1));
    assert!(view.rows.iter().flatten().all(Option::is_none));
    let active = view.active.expect("active piece");
    // The piece has spawned in the hidden buffer and dropped one row.
    assert!(active.cells.iter().all(|&(_, y)| y >= 19));
}

#[test]
fn start_level_sets_the_level() {
    assert_eq!(Game::new(7, 12).view().level, 12);
}

#[test]
fn hard_drop_locks_on_the_floor_and_scores_two_per_row() {
    let mut game = Game::new(11, 1);
    let rows = lowest_row(&game);
    game.tick(&[Input::HardDrop]);
    let view = game.view();
    assert_eq!(view.score, 2 * rows as u32);
    let locked = view.rows.iter().flatten().filter(|c| c.is_some()).count();
    assert_eq!(locked, 4);
    assert!(view.rows[0].iter().any(Option::is_some));
    assert!(view.active.is_some());
}

#[test]
fn gravity_pulls_the_piece_down_slowly_at_level_1() {
    let mut game = Game::new(5, 1);
    let start = lowest_row(&game);
    for _ in 0..58 {
        game.tick(&[]);
    }
    assert_eq!(lowest_row(&game), start);
    game.tick(&[]);
    assert_eq!(lowest_row(&game), start - 1);
}

#[test]
fn soft_drop_scores_one_point_per_row() {
    let mut game = Game::new(5, 1);
    let start = lowest_row(&game);
    game.tick(&[Input::SoftDrop]);
    game.tick(&[Input::SoftDrop]);
    game.tick(&[Input::SoftDrop]);
    assert_eq!(lowest_row(&game), start - 3);
    assert_eq!(game.view().score, 3);
}

#[test]
fn a_resting_piece_locks_after_the_lock_delay() {
    let mut game = Game::new(5, 20);
    // At level 20 the piece reaches the floor in the first tick.
    game.tick(&[]);
    assert!(game.view().rows.iter().flatten().all(Option::is_none));
    for _ in 0..29 {
        game.tick(&[]);
    }
    assert!(game.view().rows.iter().flatten().all(Option::is_none));
    game.tick(&[]);
    assert!(game.view().rows.iter().flatten().any(Option::is_some));
}

#[test]
fn stacking_in_the_middle_ends_the_game() {
    let mut game = Game::new(21, 1);
    for _ in 0..200 {
        if game.view().phase == Phase::GameOver {
            break;
        }
        game.tick(&[Input::HardDrop]);
    }
    let view = game.view();
    assert_eq!(view.phase, Phase::GameOver);
    assert!(view.active.is_none());
    // Further input changes nothing.
    game.tick(&[Input::Left, Input::HardDrop, Input::RotateCw]);
    assert_eq!(game.view(), view);
}

#[test]
fn equal_seeds_and_scripts_give_equal_views_at_every_tick() {
    let mut a = Game::new(99, 3);
    let mut b = Game::new(99, 3);
    for tick in 0..3000 {
        let inputs = script(tick);
        a.tick(&inputs);
        b.tick(&inputs);
        assert_eq!(a.view(), b.view(), "views differ at tick {tick}");
    }
}

#[test]
fn different_seeds_give_different_games() {
    let mut views = Vec::new();
    for seed in 0..8u64 {
        let mut game = Game::new(seed, 1);
        for tick in 0..200 {
            game.tick(&script(tick));
        }
        views.push(game.view());
    }
    assert!(views.iter().any(|v| v != &views[0]));
}
