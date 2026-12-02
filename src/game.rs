//! Game state machine: spawning, gravity, soft and hard drop, lock delay,
//! scoring and levels. See `README.md` for the rules.

use std::collections::VecDeque;

use crate::bag::{Bag, SplitMix64};
use crate::board::{Board, VISIBLE_HEIGHT, WIDTH};
use crate::piece::{Kind, Rotation, kicks};

/// Number of upcoming pieces kept in the queue.
pub const QUEUE_LEN: usize = 5;
/// Ticks a resting piece waits before it locks.
const LOCK_DELAY_TICKS: u32 = 30;
/// Maximum number of lock timer restarts per piece.
const MAX_LOCK_RESETS: u32 = 15;
/// Ticks a `SoftDrop` input keeps soft drop active.
const SOFT_DROP_TICKS: u32 = 6;
/// Row (inclusive) from which a locked piece counts as outside the visible field.
const LOCK_OUT_ROW: i32 = VISIBLE_HEIGHT as i32;

/// A player input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Left,
    Right,
    SoftDrop,
    HardDrop,
    RotateCw,
    RotateCcw,
    Hold,
    Pause,
    Restart,
}

/// The phase of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Playing,
    Paused,
    GameOver,
}

/// The active piece as seen by the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveView {
    pub kind: Kind,
    pub rotation: Rotation,
    /// Absolute cells, `(x, y)` with `y` upward.
    pub cells: [(i32, i32); 4],
}

/// A read-only snapshot of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// The visible rows, bottom row first.
    pub rows: [[Option<Kind>; WIDTH]; VISIBLE_HEIGHT],
    pub active: Option<ActiveView>,
    /// Absolute cells of the ghost piece. Present whenever there is an active piece.
    pub ghost: Option<[(i32, i32); 4]>,
    /// The held piece, if any.
    pub hold: Option<Kind>,
    /// Whether `Hold` can be used for the active piece.
    pub hold_available: bool,
    /// The next pieces, first to be spawned first.
    pub next: [Kind; QUEUE_LEN],
    pub score: u32,
    pub level: u32,
    pub lines: u32,
    pub phase: Phase,
}

#[derive(Clone, Copy, Debug)]
struct Active {
    kind: Kind,
    rotation: Rotation,
    /// Bottom-left corner of the bounding box.
    x: i32,
    y: i32,
}

/// Gravity in milli-rows per tick for `level`.
pub fn gravity_milli(level: u32) -> u32 {
    const TABLE: [u32; 19] = [
        17, 21, 27, 35, 47, 64, 88, 124, 178, 260, 388, 591, 918, 1457, 2361, 3909, 6614, 11438,
        20000,
    ];
    match level {
        0 | 1 => TABLE[0],
        2..=19 => TABLE[level as usize - 1],
        _ => 20000,
    }
}

/// Spawn position of `kind`: the bounding box's top row is row 21, and the
/// box's left edge is column 3 (column 4 for `O`).
pub fn spawn_position(kind: Kind) -> (i32, i32) {
    let x = if kind == Kind::O { 4 } else { 3 };
    (x, 22 - kind.box_size())
}

/// The game state.
#[derive(Clone, Debug)]
pub struct Game {
    seed: u64,
    board: Board,
    bag: Bag,
    queue: VecDeque<Kind>,
    active: Option<Active>,
    hold: Option<Kind>,
    hold_used: bool,
    phase: Phase,
    start_level: u32,
    score: u32,
    lines: u32,
    /// Gravity accumulator in milli-rows.
    gravity_acc: u32,
    /// Remaining ticks of soft drop.
    soft_ticks: u32,
    /// Remaining ticks of the lock delay, if it is running.
    lock_timer: Option<u32>,
    /// Lock timer restarts used by the active piece.
    lock_resets: u32,
    /// Lowest row the active piece's box has reached.
    lowest_y: i32,
}

impl Game {
    /// Creates a game with the given seed and start level. A start level
    /// below 1 is treated as 1.
    pub fn new(seed: u64, start_level: u32) -> Game {
        let mut game = Game {
            seed,
            board: Board::new(),
            bag: Bag::new(seed),
            queue: VecDeque::with_capacity(QUEUE_LEN + 1),
            active: None,
            hold: None,
            hold_used: false,
            phase: Phase::Playing,
            start_level: start_level.max(1),
            score: 0,
            lines: 0,
            gravity_acc: 0,
            soft_ticks: 0,
            lock_timer: None,
            lock_resets: 0,
            lowest_y: 0,
        };
        game.refill_queue();
        game.spawn();
        game
    }

    /// The current level: the start level plus one per 10 cleared lines.
    pub fn level(&self) -> u32 {
        self.start_level + self.lines / 10
    }

    /// Applies the inputs received since the previous tick, then advances the
    /// simulation by one tick.
    ///
    /// Order within a tick: the running lock timer counts down; the inputs
    /// are applied in order; gravity acts; the piece locks if the lock timer
    /// has reached zero. The simulation advances only if the game was
    /// `Playing` at the start of the tick, is `Playing` after the inputs and
    /// was not restarted by them.
    pub fn tick(&mut self, inputs: &[Input]) {
        let was_playing = self.phase == Phase::Playing;
        if was_playing && let Some(t) = self.lock_timer {
            self.lock_timer = Some(t.saturating_sub(1));
        }
        let mut restarted = false;
        for &input in inputs {
            if input == Input::Restart {
                self.restart();
                restarted = true;
            } else {
                self.apply_input(input);
            }
        }
        if !was_playing || restarted || self.phase != Phase::Playing {
            return;
        }
        self.apply_gravity();
        if self.lock_timer == Some(0) {
            self.lock_active();
        }
    }

    /// A read-only snapshot for the renderer.
    pub fn view(&self) -> View {
        let mut rows = [[None; WIDTH]; VISIBLE_HEIGHT];
        for (y, row) in rows.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                *cell = self.board.get(x as i32, y as i32);
            }
        }
        let mut next = [Kind::I; QUEUE_LEN];
        for (slot, kind) in next.iter_mut().zip(self.queue.iter()) {
            *slot = *kind;
        }
        let drop = self.drop_distance();
        View {
            rows,
            active: self.active.map(|a| ActiveView {
                kind: a.kind,
                rotation: a.rotation,
                cells: Board::piece_cells(a.kind, a.rotation, a.x, a.y),
            }),
            ghost: self
                .active
                .map(|a| Board::piece_cells(a.kind, a.rotation, a.x, a.y - drop)),
            hold: self.hold,
            hold_available: self.active.is_some() && !self.hold_used,
            next,
            score: self.score,
            level: self.level(),
            lines: self.lines,
            phase: self.phase,
        }
    }

    fn refill_queue(&mut self) {
        while self.queue.len() < QUEUE_LEN {
            let kind = self.bag.next_kind();
            self.queue.push_back(kind);
        }
    }

    /// Takes the next piece from the queue and places it at the spawn
    /// position, then lets it fall one row if that row is free. Ends the game
    /// if the spawn position is blocked.
    fn spawn(&mut self) {
        let kind = self.queue.pop_front().expect("queue is never empty");
        self.refill_queue();
        self.spawn_kind(kind);
    }

    /// Spawns a piece of `kind`; see [`Game::spawn`].
    fn spawn_kind(&mut self, kind: Kind) {
        let (x, y) = spawn_position(kind);
        self.gravity_acc = 0;
        self.lock_timer = None;
        self.lock_resets = 0;
        self.lowest_y = y;
        if self.board.collides(kind, Rotation::Spawn, x, y) {
            self.active = None;
            self.phase = Phase::GameOver;
            return;
        }
        self.active = Some(Active {
            kind,
            rotation: Rotation::Spawn,
            x,
            y,
        });
        if self.can_move(0, -1) {
            self.set_position(x, y - 1);
        }
        self.after_move(false);
    }

    fn apply_input(&mut self, input: Input) {
        match (self.phase, input) {
            (Phase::GameOver, _) => return,
            (Phase::Paused, Input::Pause) => {
                self.phase = Phase::Playing;
                return;
            }
            (Phase::Paused, _) => return,
            (Phase::Playing, Input::Pause) => {
                self.phase = Phase::Paused;
                return;
            }
            (Phase::Playing, _) => {}
        }
        match input {
            Input::Left => self.shift(-1),
            Input::Right => self.shift(1),
            Input::SoftDrop => self.soft_ticks = SOFT_DROP_TICKS,
            Input::HardDrop => self.hard_drop(),
            Input::RotateCw => self.rotate(true),
            Input::RotateCcw => self.rotate(false),
            Input::Hold => self.hold_piece(),
            Input::Pause | Input::Restart => unreachable!("handled by tick"),
        }
    }

    fn can_move(&self, dx: i32, dy: i32) -> bool {
        match self.active {
            Some(a) => !self.board.collides(a.kind, a.rotation, a.x + dx, a.y + dy),
            None => false,
        }
    }

    fn set_position(&mut self, x: i32, y: i32) {
        if let Some(a) = self.active.as_mut() {
            a.x = x;
            a.y = y;
        }
    }

    fn shift(&mut self, dx: i32) {
        if self.can_move(dx, 0)
            && let Some(a) = self.active
        {
            self.set_position(a.x + dx, a.y);
            self.after_move(true);
        }
    }

    /// Rotates with SRS wall kicks. Does nothing if every offset collides.
    fn rotate(&mut self, clockwise: bool) {
        let Some(a) = self.active else { return };
        let to = if clockwise {
            a.rotation.cw()
        } else {
            a.rotation.ccw()
        };
        for &(dx, dy) in kicks(a.kind, a.rotation, to) {
            if !self.board.collides(a.kind, to, a.x + dx, a.y + dy) {
                if let Some(active) = self.active.as_mut() {
                    active.rotation = to;
                    active.x = a.x + dx;
                    active.y = a.y + dy;
                }
                self.after_move(true);
                return;
            }
        }
    }

    /// Swaps the active piece with the held piece, or stores it and spawns
    /// the next one if nothing is held. Allowed once per piece.
    fn hold_piece(&mut self) {
        let Some(a) = self.active else { return };
        if self.hold_used {
            return;
        }
        let previous = self.hold.replace(a.kind);
        match previous {
            Some(kind) => self.spawn_kind(kind),
            None => self.spawn(),
        }
        self.hold_used = true;
    }

    /// Starts a new game with a seed derived from the previous seed and the
    /// same start level.
    fn restart(&mut self) {
        let seed = SplitMix64::new(self.seed).next_u64();
        *self = Game::new(seed, self.start_level);
    }

    /// Rows the active piece can still fall.
    fn drop_distance(&self) -> i32 {
        let Some(a) = self.active else { return 0 };
        let mut d = 0;
        while !self.board.collides(a.kind, a.rotation, a.x, a.y - d - 1) {
            d += 1;
        }
        d
    }

    fn hard_drop(&mut self) {
        let Some(a) = self.active else { return };
        let d = self.drop_distance();
        self.set_position(a.x, a.y - d);
        self.score = self.score.saturating_add(2 * d as u32);
        self.lock_active();
    }

    /// Updates the lowest row reached and the lock timer after the active
    /// piece moved, rotated, spawned or fell.
    fn after_move(&mut self, by_input: bool) {
        let Some(a) = self.active else { return };
        if a.y < self.lowest_y {
            self.lowest_y = a.y;
            self.lock_resets = 0;
        }
        if self.can_move(0, -1) {
            self.lock_timer = None;
            return;
        }
        match self.lock_timer {
            None => self.lock_timer = Some(LOCK_DELAY_TICKS),
            Some(_) if by_input && self.lock_resets < MAX_LOCK_RESETS => {
                self.lock_timer = Some(LOCK_DELAY_TICKS);
                self.lock_resets += 1;
            }
            Some(_) => {}
        }
    }

    fn apply_gravity(&mut self) {
        if self.active.is_none() {
            return;
        }
        let soft = self.soft_ticks > 0;
        if soft {
            self.soft_ticks -= 1;
        }
        let base = gravity_milli(self.level());
        let per_tick = if soft { (base * 20).max(1000) } else { base };
        self.gravity_acc += per_tick;
        let mut moved = false;
        while self.gravity_acc >= 1000 {
            if let Some(a) = self.active
                && self.can_move(0, -1)
            {
                self.set_position(a.x, a.y - 1);
                self.gravity_acc -= 1000;
                if soft {
                    self.score = self.score.saturating_add(1);
                }
                moved = true;
            } else {
                break;
            }
        }
        if !self.can_move(0, -1) {
            self.gravity_acc = 0;
        }
        if moved {
            self.after_move(false);
        }
    }

    /// Writes the active piece into the board, scores the line clears and
    /// spawns the next piece. Ends the game on lock out.
    fn lock_active(&mut self) {
        let Some(a) = self.active.take() else { return };
        let placed = self.board.lock(a.kind, a.rotation, a.x, a.y);
        debug_assert!(placed, "the active piece never overlaps locked cells");
        let lock_out = Board::piece_cells(a.kind, a.rotation, a.x, a.y)
            .iter()
            .all(|&(_, y)| y >= LOCK_OUT_ROW);
        let cleared = self.board.clear_lines();
        let base = match cleared {
            0 => 0,
            1 => 100,
            2 => 300,
            3 => 500,
            _ => 800,
        };
        self.score = self.score.saturating_add(base * self.level());
        self.lines += cleared;
        self.hold_used = false;
        if lock_out {
            self.phase = Phase::GameOver;
            return;
        }
        self.spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game whose active piece is replaced by `kind` at `(x, y)`.
    fn game_with(kind: Kind, rotation: Rotation, x: i32, y: i32) -> Game {
        let mut game = Game::new(1, 1);
        game.place(kind, rotation, x, y);
        game
    }

    impl Game {
        fn place(&mut self, kind: Kind, rotation: Rotation, x: i32, y: i32) {
            self.active = Some(Active {
                kind,
                rotation,
                x,
                y,
            });
            self.gravity_acc = 0;
            self.lock_timer = None;
            self.lock_resets = 0;
            self.lowest_y = y;
            self.after_move(false);
        }

        fn box_pos(&self) -> (i32, i32) {
            let a = self.active.expect("active piece");
            (a.x, a.y)
        }

        /// Fills row `y` with locked cells except in the columns `gaps`.
        fn fill_row(&mut self, y: i32, gaps: &[i32]) {
            for x in 0..WIDTH as i32 {
                if !gaps.contains(&x) {
                    self.board.set(x, y, Some(Kind::T));
                }
            }
        }

        /// Fills rows `0..rows` except column 9.
        fn fill_rows_except_last_column(&mut self, rows: i32) {
            for y in 0..rows {
                self.fill_row(y, &[9]);
            }
        }
    }

    #[test]
    fn gravity_table_matches_the_spec() {
        let expected = [
            17, 21, 27, 35, 47, 64, 88, 124, 178, 260, 388, 591, 918, 1457, 2361, 3909, 6614,
            11438, 20000, 20000,
        ];
        for (i, want) in expected.iter().enumerate() {
            assert_eq!(gravity_milli(i as u32 + 1), *want, "level {}", i + 1);
        }
        assert_eq!(gravity_milli(0), 17);
        assert_eq!(gravity_milli(35), 20000);
    }

    #[test]
    fn spawn_positions() {
        assert_eq!(spawn_position(Kind::I), (3, 18));
        assert_eq!(spawn_position(Kind::O), (4, 20));
        for kind in [Kind::T, Kind::S, Kind::Z, Kind::J, Kind::L] {
            assert_eq!(spawn_position(kind), (3, 19));
        }
    }

    #[test]
    fn new_game_spawns_one_row_below_the_spawn_position() {
        let game = Game::new(3, 1);
        let a = game.active.expect("active piece");
        let (x, y) = spawn_position(a.kind);
        assert_eq!((a.x, a.y), (x, y - 1));
        assert_eq!(a.rotation, Rotation::Spawn);
        assert_eq!(game.phase, Phase::Playing);
        assert_eq!(game.queue.len(), QUEUE_LEN);
    }

    #[test]
    fn start_level_is_at_least_one() {
        assert_eq!(Game::new(1, 0).level(), 1);
        assert_eq!(Game::new(1, 7).level(), 7);
    }

    #[test]
    fn gravity_at_level_1_drops_a_row_after_59_ticks() {
        let mut game = game_with(Kind::T, Rotation::Spawn, 3, 19);
        for _ in 0..58 {
            game.tick(&[]);
        }
        assert_eq!(game.box_pos(), (3, 19));
        game.tick(&[]);
        assert_eq!(game.box_pos(), (3, 18));
        // 17 * 59 = 1003, so 3 milli-rows carry over.
        assert_eq!(game.gravity_acc, 3);
    }

    #[test]
    fn gravity_at_level_10_drops_a_row_every_fourth_tick() {
        let mut game = Game::new(1, 10);
        game.place(Kind::T, Rotation::Spawn, 3, 19);
        for _ in 0..3 {
            game.tick(&[]);
        }
        assert_eq!(game.box_pos(), (3, 19));
        game.tick(&[]);
        assert_eq!(game.box_pos(), (3, 18));
        assert_eq!(game.gravity_acc, 40);
    }

    #[test]
    fn gravity_at_level_20_reaches_the_floor_in_one_tick() {
        let mut game = Game::new(1, 20);
        game.place(Kind::T, Rotation::Spawn, 3, 19);
        game.tick(&[]);
        // The T box rests with its middle row on row 0.
        assert_eq!(game.box_pos(), (3, -1));
        assert_eq!(game.gravity_acc, 0);
        assert!(game.lock_timer.is_some());
    }

    #[test]
    fn accumulator_is_cleared_while_resting() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 4, 0);
        for _ in 0..10 {
            game.tick(&[]);
        }
        assert_eq!(game.gravity_acc, 0);
    }

    #[test]
    fn shifting_moves_one_column_and_stops_at_walls() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 1, 10);
        game.tick(&[Input::Left]);
        assert_eq!(game.box_pos().0, 0);
        game.tick(&[Input::Left]);
        assert_eq!(game.box_pos().0, 0);
        game.tick(&[Input::Right, Input::Right]);
        assert_eq!(game.box_pos().0, 2);
        let mut game = game_with(Kind::O, Rotation::Spawn, 8, 10);
        game.tick(&[Input::Right]);
        assert_eq!(game.box_pos().0, 8);
    }

    #[test]
    fn rotation_applies_the_first_kick_that_fits() {
        // T in state Right with its box one column past the left wall. The
        // spawn state would leave the field, so the R to 0 kick (+1, 0) applies.
        let mut game = game_with(Kind::T, Rotation::Right, -1, 10);
        game.tick(&[Input::RotateCcw]);
        let a = game.active.unwrap();
        assert_eq!(a.rotation, Rotation::Spawn);
        assert_eq!((a.x, a.y), (0, 10));
    }

    #[test]
    fn rotation_without_a_wall_does_not_move_the_box() {
        let mut game = game_with(Kind::T, Rotation::Spawn, 3, 10);
        game.tick(&[Input::RotateCw]);
        let a = game.active.unwrap();
        assert_eq!(a.rotation, Rotation::Right);
        assert_eq!((a.x, a.y), (3, 10));
    }

    #[test]
    fn rotation_that_fits_nowhere_changes_nothing() {
        let mut game = game_with(Kind::I, Rotation::Spawn, 3, 10);
        // Everything around the horizontal I (row 12, columns 3 to 6) is solid.
        for y in 8..17 {
            let gaps: &[i32] = if y == 12 { &[3, 4, 5, 6] } else { &[] };
            game.fill_row(y, gaps);
        }
        let before = game.box_pos();
        game.apply_input(Input::RotateCw);
        game.apply_input(Input::RotateCcw);
        assert_eq!(game.box_pos(), before);
        assert_eq!(game.active.unwrap().rotation, Rotation::Spawn);
    }

    #[test]
    fn soft_drop_lasts_six_ticks_and_scores_a_point_per_row() {
        let mut game = game_with(Kind::T, Rotation::Spawn, 3, 30);
        game.tick(&[Input::SoftDrop]);
        assert_eq!(game.box_pos(), (3, 29));
        assert_eq!(game.score, 1);
        for _ in 0..5 {
            game.tick(&[]);
        }
        assert_eq!(game.box_pos(), (3, 24));
        assert_eq!(game.score, 6);
        // Soft drop has ended; normal gravity adds no rows or points.
        game.tick(&[]);
        assert_eq!(game.box_pos(), (3, 24));
        assert_eq!(game.score, 6);
    }

    #[test]
    fn repeated_soft_drop_inputs_extend_it() {
        let mut game = game_with(Kind::T, Rotation::Spawn, 3, 30);
        for _ in 0..10 {
            game.tick(&[Input::SoftDrop]);
        }
        assert_eq!(game.box_pos(), (3, 20));
        assert_eq!(game.score, 10);
    }

    #[test]
    fn hard_drop_scores_two_per_row_and_locks_at_once() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 4, 12);
        game.tick(&[Input::HardDrop]);
        assert_eq!(game.score, 24);
        assert_eq!(game.board.get(4, 0), Some(Kind::O));
        assert_eq!(game.board.get(5, 1), Some(Kind::O));
        // A new piece is in play.
        assert!(game.active.is_some());
        assert_ne!(game.box_pos().1, 0);
    }

    #[test]
    fn lock_delay_expires_after_30_ticks() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 4, 0);
        assert_eq!(game.lock_timer, Some(30));
        for _ in 0..29 {
            game.tick(&[]);
        }
        assert!(game.board.is_empty());
        game.tick(&[]);
        assert!(!game.board.is_empty());
    }

    #[test]
    fn moving_while_resting_restarts_the_lock_timer() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 4, 0);
        for _ in 0..10 {
            game.tick(&[]);
        }
        game.tick(&[Input::Left]);
        assert_eq!(game.lock_resets, 1);
        for _ in 0..29 {
            game.tick(&[]);
        }
        assert!(game.board.is_empty());
        game.tick(&[]);
        assert!(!game.board.is_empty());
    }

    #[test]
    fn the_fifteenth_restart_is_the_last() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 4, 0);
        for i in 0..15 {
            game.tick(&[if i % 2 == 0 {
                Input::Left
            } else {
                Input::Right
            }]);
        }
        assert_eq!(game.lock_resets, 15);
        assert_eq!(game.lock_timer, Some(30));
        // Further moves no longer restart the timer.
        for i in 0..30 {
            assert!(game.board.is_empty(), "locked early at tick {i}");
            game.tick(&[if i % 2 == 0 {
                Input::Left
            } else {
                Input::Right
            }]);
        }
        assert!(!game.board.is_empty());
        assert_eq!(game.lock_resets, 0, "a new piece starts with a fresh count");
    }

    #[test]
    fn leaving_the_surface_cancels_the_lock_timer() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 4, 2);
        // A ledge under the left half of the O only.
        game.board.lock(Kind::O, Rotation::Spawn, 4, 0);
        game.place(Kind::O, Rotation::Spawn, 4, 2);
        assert_eq!(game.lock_timer, Some(30));
        game.tick(&[Input::Right, Input::Right]);
        // Two columns right the O sits at x = 6 with nothing below it.
        assert_eq!(game.box_pos().0, 6);
        assert_eq!(game.lock_timer, None);
    }

    #[test]
    fn restart_counter_resets_on_a_new_lowest_row() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 4, 5);
        game.lock_resets = 15;
        game.lowest_y = 5;
        game.set_position(4, 4);
        game.after_move(false);
        assert_eq!(game.lowest_y, 4);
        assert_eq!(game.lock_resets, 0);
        // Moving back up does not reset it.
        game.lock_resets = 3;
        game.set_position(4, 5);
        game.after_move(false);
        assert_eq!(game.lock_resets, 3);
    }

    fn clear_rows_with_vertical_i(rows: i32, start_level: u32) -> Game {
        let mut game = Game::new(1, start_level);
        game.fill_rows_except_last_column(rows);
        game
    }

    #[test]
    fn line_clear_scores_by_row_count_and_level() {
        let table = [(1i32, 100u32), (2, 300), (3, 500), (4, 800)];
        for level in [1u32, 3] {
            for (rows, points) in table {
                let mut game = clear_rows_with_vertical_i(rows, level);
                // Vertical I (state Right) in column 9, rows 0..4.
                game.place(Kind::I, Rotation::Right, 7, 0);
                game.tick(&[Input::HardDrop]);
                assert_eq!(game.lines, rows as u32, "{rows} rows");
                assert_eq!(game.score, points * level, "{rows} rows at level {level}");
            }
        }
    }

    #[test]
    fn level_rises_every_ten_lines_and_scoring_uses_the_level_before() {
        for (before, level_before, level_after) in [(9u32, 1u32, 2u32), (19, 2, 3), (29, 3, 4)] {
            let mut game = clear_rows_with_vertical_i(1, 1);
            game.lines = before;
            assert_eq!(game.level(), level_before);
            game.place(Kind::I, Rotation::Right, 7, 0);
            game.tick(&[Input::HardDrop]);
            assert_eq!(game.lines, before + 1);
            assert_eq!(game.level(), level_after);
            // 100 points for one line at the level before the lock.
            assert_eq!(game.score, 100 * level_before);
        }
    }

    #[test]
    fn level_includes_the_start_level() {
        let mut game = clear_rows_with_vertical_i(1, 5);
        game.lines = 9;
        game.place(Kind::I, Rotation::Right, 7, 0);
        game.tick(&[Input::HardDrop]);
        assert_eq!(game.level(), 6);
    }

    #[test]
    fn clearing_non_adjacent_rows_scores_by_the_count() {
        let mut game = Game::new(1, 1);
        game.fill_row(0, &[9]);
        game.fill_row(1, &[5, 9]);
        game.fill_row(2, &[9]);
        game.fill_row(3, &[5, 9]);
        game.place(Kind::I, Rotation::Right, 7, 0);
        game.tick(&[Input::HardDrop]);
        assert_eq!(game.lines, 2);
        assert_eq!(game.score, 300);
        // The partial rows fall to rows 0 and 1.
        assert_eq!(game.board.get(5, 0), None);
        assert_eq!(game.board.get(4, 0), Some(Kind::T));
        assert_eq!(game.board.get(9, 0), Some(Kind::I));
    }

    #[test]
    fn lock_out_ends_the_game() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 4, 22);
        game.lock_active();
        assert_eq!(game.phase, Phase::GameOver);
        assert!(game.active.is_none());
    }

    #[test]
    fn a_piece_partly_in_the_visible_field_does_not_lock_out() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 0, 19);
        game.lock_active();
        assert_eq!(game.phase, Phase::Playing);
    }

    #[test]
    fn block_out_ends_the_game() {
        let mut game = Game::new(1, 1);
        game.board.lock(Kind::O, Rotation::Spawn, 3, 20);
        game.board.lock(Kind::O, Rotation::Spawn, 5, 20);
        game.spawn();
        assert_eq!(game.phase, Phase::GameOver);
        assert!(game.active.is_none());
    }

    #[test]
    fn ticks_are_ignored_after_game_over() {
        let mut game = Game::new(1, 1);
        game.board.lock(Kind::O, Rotation::Spawn, 3, 20);
        game.board.lock(Kind::O, Rotation::Spawn, 5, 20);
        game.spawn();
        let before = game.view();
        game.tick(&[Input::Left, Input::HardDrop]);
        assert_eq!(game.view(), before);
    }

    #[test]
    fn view_shows_locked_cells_and_the_active_piece() {
        let mut game = Game::new(1, 1);
        game.board.lock(Kind::O, Rotation::Spawn, 0, 0);
        let view = game.view();
        assert_eq!(view.rows[0][0], Some(Kind::O));
        assert_eq!(view.rows[1][1], Some(Kind::O));
        assert_eq!(view.rows[2][0], None);
        let active = view.active.expect("active piece");
        let a = game.active.unwrap();
        assert_eq!(active.kind, a.kind);
        assert_eq!(
            active.cells,
            Board::piece_cells(a.kind, a.rotation, a.x, a.y)
        );
    }

    fn bag_sequence(seed: u64, n: usize) -> Vec<Kind> {
        let mut bag = Bag::new(seed);
        (0..n).map(|_| bag.next_kind()).collect()
    }

    #[test]
    fn pieces_come_from_the_bag_through_the_next_queue() {
        let seq = bag_sequence(8, 6);
        let game = Game::new(8, 1);
        let view = game.view();
        assert_eq!(view.active.unwrap().kind, seq[0]);
        assert_eq!(view.next.to_vec(), seq[1..6].to_vec());
    }

    #[test]
    fn the_next_queue_advances_on_every_spawn() {
        let seq = bag_sequence(8, 20);
        let mut game = Game::new(8, 1);
        for i in 1..=10 {
            game.tick(&[Input::HardDrop]);
            let view = game.view();
            assert_eq!(view.active.unwrap().kind, seq[i], "piece {i}");
            assert_eq!(view.next.to_vec(), seq[i + 1..i + 6].to_vec());
        }
    }

    #[test]
    fn first_hold_stores_the_piece_and_spawns_the_next() {
        let seq = bag_sequence(4, 7);
        let mut game = Game::new(4, 1);
        assert!(game.view().hold_available);
        assert_eq!(game.view().hold, None);
        game.tick(&[Input::Hold]);
        let view = game.view();
        assert_eq!(view.hold, Some(seq[0]));
        assert_eq!(view.active.unwrap().kind, seq[1]);
        assert_eq!(view.next.to_vec(), seq[2..7].to_vec());
        assert!(!view.hold_available);
    }

    #[test]
    fn hold_swaps_with_the_held_piece_and_spawns_it_upright_at_the_top() {
        let seq = bag_sequence(4, 8);
        let mut game = Game::new(4, 1);
        game.tick(&[Input::Hold]);
        game.tick(&[Input::HardDrop]);
        assert!(game.view().hold_available);
        // Rotate and move the active piece, then swap.
        game.tick(&[Input::Left, Input::RotateCw]);
        let current = game.view().active.unwrap().kind;
        game.tick(&[Input::Hold]);
        let view = game.view();
        assert_eq!(current, seq[2]);
        assert_eq!(view.hold, Some(current));
        assert_eq!(view.active.unwrap().kind, seq[0]);
        let a = game.active.unwrap();
        assert_eq!(a.rotation, Rotation::Spawn);
        let (x, y) = spawn_position(seq[0]);
        assert_eq!((a.x, a.y), (x, y - 1));
        // The queue is untouched by a swap.
        assert_eq!(view.next.to_vec(), seq[3..8].to_vec());
    }

    #[test]
    fn hold_can_be_used_once_per_piece() {
        let mut game = Game::new(4, 1);
        game.tick(&[Input::Hold]);
        let before = game.view();
        game.tick(&[Input::Hold, Input::Hold]);
        let after = game.view();
        assert_eq!(after.hold, before.hold);
        assert_eq!(after.active.unwrap().kind, before.active.unwrap().kind);
        assert!(!after.hold_available);
    }

    #[test]
    fn hold_is_available_again_after_a_lock() {
        let mut game = Game::new(4, 1);
        game.tick(&[Input::Hold]);
        assert!(!game.view().hold_available);
        game.tick(&[Input::HardDrop]);
        assert!(game.view().hold_available);
        game.tick(&[Input::Hold]);
        assert!(!game.view().hold_available);
    }

    #[test]
    fn held_piece_that_cannot_spawn_ends_the_game() {
        let mut game = Game::new(4, 1);
        game.tick(&[Input::Hold]);
        game.tick(&[Input::HardDrop]);
        // Block the spawn area; the swapped-in piece blocks out.
        game.board.lock(Kind::O, Rotation::Spawn, 3, 20);
        game.board.lock(Kind::O, Rotation::Spawn, 5, 20);
        game.tick(&[Input::Hold]);
        assert_eq!(game.phase, Phase::GameOver);
    }

    #[test]
    fn ghost_is_the_active_piece_dropped_to_the_surface() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 4, 12);
        let view = game.view();
        let ghost = view.ghost.unwrap();
        let active = view.active.unwrap();
        for (g, a) in ghost.iter().zip(active.cells.iter()) {
            assert_eq!(g.0, a.0);
            assert_eq!(g.1, a.1 - 12);
        }
        game.board.lock(Kind::O, Rotation::Spawn, 4, 0);
        let ghost = game.view().ghost.unwrap();
        assert_eq!(ghost.iter().map(|c| c.1).min(), Some(2));
    }

    #[test]
    fn ghost_equals_the_piece_when_it_rests() {
        let game = game_with(Kind::O, Rotation::Spawn, 4, 0);
        let view = game.view();
        assert_eq!(view.ghost, view.active.map(|a| a.cells));
    }

    #[test]
    fn pause_stops_the_simulation_and_ignores_other_input() {
        let mut game = game_with(Kind::T, Rotation::Spawn, 3, 30);
        game.tick(&[Input::Pause]);
        assert_eq!(game.phase, Phase::Paused);
        let before = game.view();
        for _ in 0..100 {
            game.tick(&[Input::Left, Input::SoftDrop, Input::HardDrop, Input::Hold]);
        }
        assert_eq!(game.view(), before);
        game.tick(&[Input::Pause]);
        assert_eq!(game.phase, Phase::Playing);
        // The tick that resumes does not advance the simulation.
        assert_eq!(game.box_pos(), (3, 30));
        game.tick(&[Input::Left]);
        assert_eq!(game.box_pos(), (2, 30));
    }

    #[test]
    fn pause_does_not_advance_the_lock_timer() {
        let mut game = game_with(Kind::O, Rotation::Spawn, 4, 0);
        for _ in 0..10 {
            game.tick(&[]);
        }
        game.tick(&[Input::Pause]);
        for _ in 0..100 {
            game.tick(&[]);
        }
        game.tick(&[Input::Pause]);
        assert!(game.board.is_empty());
        // The pausing tick counted down once (20 to 19); the resuming tick did not.
        for _ in 0..18 {
            game.tick(&[]);
        }
        assert!(game.board.is_empty());
        game.tick(&[]);
        assert!(!game.board.is_empty());
    }

    fn block_out(game: &mut Game) {
        game.board.lock(Kind::O, Rotation::Spawn, 3, 20);
        game.board.lock(Kind::O, Rotation::Spawn, 5, 20);
        game.spawn();
        assert_eq!(game.phase, Phase::GameOver);
    }

    #[test]
    fn game_over_accepts_only_restart() {
        let mut game = Game::new(1, 1);
        block_out(&mut game);
        let before = game.view();
        game.tick(&[Input::Pause, Input::Hold, Input::Left, Input::HardDrop]);
        assert_eq!(game.view(), before);
        game.tick(&[Input::Restart]);
        assert_eq!(game.phase, Phase::Playing);
    }

    #[test]
    fn restart_starts_a_clean_game_with_a_derived_seed_and_the_same_level() {
        let mut game = Game::new(1, 6);
        game.tick(&[Input::Hold]);
        for _ in 0..5 {
            game.tick(&[Input::HardDrop]);
        }
        assert!(game.score > 0);
        game.tick(&[Input::Restart]);
        let derived = SplitMix64::new(1).next_u64();
        let fresh = Game::new(derived, 6);
        assert_eq!(game.view(), fresh.view());
        let view = game.view();
        assert_eq!((view.score, view.lines, view.level), (0, 0, 6));
        assert_eq!(view.hold, None);
        assert!(view.hold_available);
        assert!(view.rows.iter().flatten().all(Option::is_none));
    }

    #[test]
    fn restart_works_while_paused_and_chains_seeds() {
        let mut game = Game::new(1, 1);
        game.tick(&[Input::Pause]);
        game.tick(&[Input::Restart]);
        assert_eq!(game.phase, Phase::Playing);
        let first = SplitMix64::new(1).next_u64();
        assert_eq!(game.seed, first);
        game.tick(&[Input::Restart]);
        assert_eq!(game.seed, SplitMix64::new(first).next_u64());
    }

    #[test]
    fn the_tick_that_restarts_does_not_advance_the_new_game() {
        let mut a = Game::new(1, 1);
        a.tick(&[Input::HardDrop]);
        a.tick(&[Input::Restart, Input::Left]);
        let mut b = Game::new(SplitMix64::new(1).next_u64(), 1);
        b.tick(&[Input::Left]);
        // Left was applied to the new game, then both were left alone.
        b.gravity_acc = 0;
        a.gravity_acc = 0;
        assert_eq!(a.view(), b.view());
    }
    }
