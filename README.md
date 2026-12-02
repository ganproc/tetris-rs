# tetris-rs

A terminal Tetris written in Rust. It follows the Tetris Guideline rules: seven tetrominoes, the Super Rotation System (SRS) with wall kicks, a 7-bag randomizer, hold, a next queue, a ghost piece, lock delay and standard line-clear scoring.

This document is the specification. Behavior that is not described here is out of scope, and any difference between this document and the code is a bug in one of them.

## Usage

Requires Rust 1.85 or newer (edition 2024) and a terminal with raw mode and ANSI color support, at least 56 columns by 24 rows.

```
git clone https://github.com/ganproc/tetris-rs.git
cd tetris-rs
cargo run --release
```

With options:

```
cargo run --release -- --seed 42 --level 5
```

Or build once and run the binary:

```
cargo build --release
./target/release/tetris
```

`--seed` fixes the randomizer seed so a game is reproducible; `--level` sets the start level (1 to 20). See [Command line](#command-line) for the full option reference and [Input](#input) for the key bindings.

## Goals

- Play like guideline Tetris in any terminal that supports raw mode and ANSI colors.
- Keep all game rules in a pure, deterministic core with no I/O, so every rule is unit-testable.
- Keep rendering and input handling in a thin shell around the core.
- Run on Linux, macOS and Windows.

## Non-goals

- T-spin detection, back-to-back bonuses, combos and perfect-clear bonuses.
- Multiplayer, networking, replays on disk, persisted high scores.
- Configurable key bindings and delayed auto shift (see [Input](#input)).
- Graphical output.

## Dependencies

| Crate | Scope | Purpose |
| --- | --- | --- |
| `crossterm` | runtime | raw mode, alternate screen, key events, colors, cursor control |

Everything else uses the Rust standard library. The pseudo-random generator, the game loop timing and the renderer's frame buffer are implemented in this repository. Tests use the built-in test harness.

## Architecture

The program has two layers. The crate is a library (the core) plus a binary (the shell), so integration tests can drive the core directly.

**Core** (`piece`, `bag`, `board`, `game`): pure logic. No terminal access, no clock, no randomness source other than a seed. The core advances only when it is given inputs and ticks, so the same seed and the same input sequence always produce the same game.

**Shell** (`input`, `render`, `main`): reads key events, translates them to core inputs, drives the fixed-timestep loop and draws the core state.

```
src/
  lib.rs      core library root, exposes the core modules to the binary and to tests
  main.rs     argument parsing, terminal setup and teardown, game loop
  piece.rs    tetromino shapes, rotation states, SRS kick tables
  bag.rs      SplitMix64 PRNG and the 7-bag randomizer
  board.rs    grid, collision, locking, line clearing
  game.rs     game state machine: gravity, lock delay, hold, scoring, levels
  input.rs    key event to Input mapping
  render.rs   frame composition and terminal drawing
tests/
  rules.rs    scenario tests against the public core API
```

### Core API

```rust
pub enum Input { Left, Right, SoftDrop, HardDrop, RotateCw, RotateCcw, Hold, Pause, Restart }

pub struct Game { /* private */ }

impl Game {
    pub fn new(seed: u64, start_level: u32) -> Game;
    /// Applies the inputs received since the previous tick, then advances the simulation by one tick.
    pub fn tick(&mut self, inputs: &[Input]);
    pub fn view(&self) -> View;   // read-only snapshot used by the renderer
}
```

`View` exposes the visible board cells, the active piece, the ghost piece, the hold piece and whether hold is available, the next queue, score, level, lines, and the phase (`Playing`, `Paused`, `GameOver`).

The view fields are: `rows` (the 20 visible rows, bottom row first), `active` (kind, rotation and absolute cells), `ghost` (absolute cells), `hold`, `hold_available`, `next` (exactly 5 kinds, first to spawn first), `score`, `level`, `lines` and `phase`. `active` and `ghost` are `None` after a block out or lock out.

### Time

The simulation runs at a fixed 60 ticks per second. The shell accumulates wall-clock time and calls `tick` once per elapsed 1/60 s step, up to 5 steps per frame to bound catch-up after a stall. The step is 16 666 666 ns. Time that is due beyond 5 steps is dropped, not carried over, and the remainder below one step is kept. Time inside the core is an integer tick count. Game speed does not depend on terminal size, redraw cost or key repeat rate.

Within one tick the core does the following, in order:

1. A running lock timer counts down by one.
2. The inputs are applied in arrival order. After a hard drop the next piece is active for the remaining inputs.
3. Gravity acts, with soft drop if it is active.
4. If the lock timer is 0, the piece locks.

The simulation advances (steps 1, 3 and 4) only if the game was `Playing` at the start of the tick, is `Playing` after the inputs, and was not restarted by them. In particular the tick that resumes from `Paused` and the tick that restarts do not advance the simulation. In `GameOver` a tick applies only `Restart`.

## Rules

### Playfield

- Width 10 columns. Height 40 rows: 20 visible rows plus a 20-row hidden buffer above them.
- Coordinates are `(x, y)` with `x` increasing to the right and `y` increasing upward. Row 0 is the bottom row. Rows 0 to 19 are visible.
- A cell is empty or holds the kind of the piece that locked there.

### Tetrominoes

Seven kinds: `I`, `O`, `T`, `S`, `Z`, `J`, `L`. Colors: `I` cyan, `O` yellow, `T` magenta, `S` green, `Z` red, `J` blue, `L` orange (256-color index 208).

Shapes are defined in a bounding box for rotation state `0` (spawn state). Rows are listed top to bottom.

```
I (4x4)      O (2x2)   T (3x3)    S (3x3)    Z (3x3)    J (3x3)    L (3x3)
....         XX        .X.        .XX        XX.        X..        ..X
XXXX         XX        XXX        XX.        .XX        XXX        XXX
....                   ...        ...        ...        ...        ...
....
```

Rotation states are `0` (spawn), `R` (one clockwise rotation), `2` and `L` (one counterclockwise rotation). A clockwise rotation maps a cell `(c, r)` in an `n x n` box (column `c`, row `r` from the top) to `(n - 1 - r, c)`. A counterclockwise rotation is the inverse. The `O` piece has a single shape in every state and never kicks.

### Spawning

- A new piece spawns in rotation state `0`. The bounding box is placed so that its left edge is at column 3 for `I`, `T`, `S`, `Z`, `J`, `L` and at column 4 for `O`.
- The top row of the shape is placed on row 21. The piece is therefore fully inside the hidden buffer.
- After spawning, the piece immediately attempts to move down one row, as in the guideline. If the spawn position overlaps a locked cell, the game ends (block out) and there is no active piece.
- A piece that locks with every cell on row 20 or above ends the game (lock out). Line clears from that lock are still scored.

### Rotation and wall kicks (SRS)

A rotation from state `a` to state `b` tries the offsets of the matching kick row in order and applies the first one for which the rotated piece does not overlap a locked cell or leave the playfield. If no offset fits, the rotation fails and the piece is unchanged. Offsets are `(dx, dy)` with `y` upward. The first offset is always `(0, 0)`.

`J`, `L`, `S`, `T`, `Z`:

| Transition | Offsets |
| --- | --- |
| 0 to R | (0,0) (-1,0) (-1,+1) (0,-2) (-1,-2) |
| R to 0 | (0,0) (+1,0) (+1,-1) (0,+2) (+1,+2) |
| R to 2 | (0,0) (+1,0) (+1,-1) (0,+2) (+1,+2) |
| 2 to R | (0,0) (-1,0) (-1,+1) (0,-2) (-1,-2) |
| 2 to L | (0,0) (+1,0) (+1,+1) (0,-2) (+1,-2) |
| L to 2 | (0,0) (-1,0) (-1,-1) (0,+2) (-1,+2) |
| L to 0 | (0,0) (-1,0) (-1,-1) (0,+2) (-1,+2) |
| 0 to L | (0,0) (+1,0) (+1,+1) (0,-2) (+1,-2) |

`I`:

| Transition | Offsets |
| --- | --- |
| 0 to R | (0,0) (-2,0) (+1,0) (-2,-1) (+1,+2) |
| R to 0 | (0,0) (+2,0) (-1,0) (+2,+1) (-1,-2) |
| R to 2 | (0,0) (-1,0) (+2,0) (-1,+2) (+2,-1) |
| 2 to R | (0,0) (+1,0) (-2,0) (+1,-2) (-2,+1) |
| 2 to L | (0,0) (+2,0) (-1,0) (+2,+1) (-1,-2) |
| L to 2 | (0,0) (-2,0) (+1,0) (-2,-1) (+1,+2) |
| L to 0 | (0,0) (+1,0) (-2,0) (+1,-2) (-2,+1) |
| 0 to L | (0,0) (-1,0) (+2,0) (-1,+2) (+2,-1) |

### Randomizer

- A bag holds one of each of the seven kinds. The bag is shuffled with Fisher-Yates and dealt one piece at a time. When it is empty, a new bag is generated.
- Shuffling walks `i` from 6 down to 1 and swaps entry `i` with entry `j = next_u64() % (i + 1)`. Entries are dealt from index 0 upward.
- The generator is SplitMix64, seeded from a 64-bit value. The default seed is derived from the system clock at startup. `--seed` fixes it.
- The next queue shows the next 5 pieces. The queue is refilled from the bag so it always holds at least 5 entries.

### Board

The board holds 40 rows of 10 cells. `Board::collides(kind, rotation, x, y)` is true when any cell of the piece, with its bounding-box corner at `(x, y)`, lies outside columns 0 to 9 or rows 0 to 39, or on a locked cell. `Board::lock` writes a piece only if it does not collide. `Board::set` writes or clears a single cell and exists for building positions in tests. `Board::clear_lines` removes every full row and returns how many were removed.

### Gravity

Gravity is expressed in milli-rows per tick. Each tick adds the current value to an accumulator. Every full 1000 units moves the piece down one row, if the cell below is free, and subtracts 1000. When the piece is resting on a surface the accumulator is cleared.

| Level | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Milli-rows per tick | 17 | 21 | 27 | 35 | 47 | 64 | 88 | 124 | 178 | 260 |

| Level | 11 | 12 | 13 | 14 | 15 | 16 | 17 | 18 | 19 | 20+ |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Milli-rows per tick | 388 | 591 | 918 | 1457 | 2361 | 3909 | 6614 | 11438 | 20000 | 20000 |

The values come from the guideline curve `(0.8 - (level - 1) * 0.007)^(level - 1)` seconds per row at 60 ticks per second, rounded, and capped at 20000 (a piece falls to the surface within one tick).

### Soft drop

While `SoftDrop` is held, gravity is multiplied by 20 with a minimum of 1000 milli-rows per tick (at least one row per tick). Each row the piece descends while soft drop is active scores 1 point, whether the row comes from the multiplied gravity or from the minimum of one row per tick.

Terminals deliver key repeat events rather than key release events. A `SoftDrop` input therefore applies soft drop for 6 ticks, counting the tick it arrives in, and each repeat sets the counter back to 6. The counter carries over to the next piece.

### Hard drop

`HardDrop` moves the piece straight down to the ghost position and locks it in the same tick, skipping lock delay. Each row descended scores 2 points.

### Lock delay

- When the active piece is resting on a surface (the cell below any of its cells is blocked), a lock timer of 30 ticks (500 ms) starts. The timer counts down at the start of each later tick (see [Time](#time)), so the piece locks on the 30th tick after the timer starts unless it is restarted or cancelled.
- A successful move or rotation that leaves the piece resting restarts the timer. The timer can be restarted at most 15 times per piece. After the 15th restart the piece locks when the timer next expires, regardless of further input.
- A successful move or rotation that leaves the piece with free space below it cancels the timer. The restart counter resets only when the piece reaches a row lower than any row it has previously occupied.
- When the timer expires the piece locks.

### Locking and line clears

On lock, the piece cells are written to the board. Every full row from row 0 to row 39 is removed and the rows above fall by the number of removed rows. Then the next piece spawns and the hold flag is cleared. There is no spawn delay (ARE) and no line-clear animation delay in the core.

### Hold

- `Hold` swaps the active piece with the held piece. If nothing is held, the active piece is stored and the next piece spawns.
- The swapped-in piece spawns at the spawn position in state `0`.
- Hold can be used once per piece. The flag is cleared when a piece locks.
- The swapped-in or newly drawn piece goes through the normal spawn procedure, including the immediate one-row drop and block out. The piece that was stored loses its rotation and position. Swapping does not touch the next queue unless nothing was held.
- `hold_available` is false while the flag is set and when there is no active piece.

### Scoring

| Event | Points |
| --- | --- |
| 1 line | 100 x level |
| 2 lines | 300 x level |
| 3 lines | 500 x level |
| 4 lines | 800 x level |
| Soft drop | 1 per row |
| Hard drop | 2 per row |

The level used is the level at the time of the lock, before the lines of that lock are counted toward the next level.

### Levels

The start level is 1 unless `--level N` is given (1 to 20). The core treats a start level below 1 as 1. Levels above 20 can be reached through line clears and use the level 20 gravity. The level increases by 1 for every 10 lines cleared: `level = start_level + lines / 10`.

### Game over and restart

The game ends on block out or lock out. In `GameOver`, only `Restart` and quit are accepted. `Restart` creates a new game with a new seed and the same start level. The new seed is the first output of a SplitMix64 generator seeded with the previous seed. `Restart` is accepted in every phase, discards the score, the board and the held piece, and is applied in input order like any other input.

### Pause

`Pause` toggles between `Playing` and `Paused`. In `Paused`, ticks do not advance the simulation, and no input other than `Pause`, `Restart` and quit is applied. The lock timer and gravity accumulator keep their values across a pause. The tick in which `Pause` is applied still counts down a running lock timer, because that happens before the inputs.

### Ghost piece

The ghost is the active piece translated straight down to the lowest position where it does not collide. It is drawn only on empty cells and never overrides locked cells or the active piece.

## Input

The shell reads crossterm key events and maps them as follows.

| Key | Input |
| --- | --- |
| Left, `a` | `Left` |
| Right, `d` | `Right` |
| Down, `s` | `SoftDrop` |
| Up, `x`, `w` | `RotateCw` |
| `z` | `RotateCcw` |
| Space | `HardDrop` |
| `c` | `Hold` |
| `p` | `Pause` |
| `r` | `Restart` |
| `q`, Esc, Ctrl-C | quit |

- Only key press and repeat events are used. Release events are ignored.
- Letter keys are case-insensitive. Ctrl with any letter other than `c` does nothing.
- Each `Left` or `Right` event moves the piece one column. Auto-repeat rate is whatever the terminal provides; the game implements no delayed auto shift.
- Inputs received between two ticks are collected in arrival order and applied at the start of the next tick.
- Ctrl-C is handled as a key event because raw mode disables the signal.
- Only the first simulation step of a frame receives the collected inputs; the extra catch-up steps of that frame receive none.

## Rendering

- The renderer composes a full frame into an in-memory buffer of cells (character, foreground, background) and writes only the cells that changed since the previous frame.
- One board cell is two terminal columns wide (`██`) so cells look square. Empty cells render as a dim `· `.
- The playfield is drawn with a box border. Only the 20 visible rows are drawn.
- Layout, left to right: the hold panel, the playfield, then the next queue, score, level and lines. The layout occupies 56 columns by 24 rows and is centered in the terminal. Within it: the hold panel is a 12x6 box at column 0, row 2, titled `HOLD` on row 1; the playfield box is 22x22 at column 13, row 1; the next panel is a 12x16 box at column 36, row 2, titled `NEXT` on row 1, with the five pieces 3 rows apart; `SCORE`, `LEVEL` and `LINES` are text lines in column 36 on rows 19 to 21.
- Hold and next pieces are drawn in their spawn state, each cell two columns wide and the piece centered in its box. The held piece is dim while hold is not available.
- While the phase is `Paused` or `GameOver`, the playfield interior is blank and shows a centered message: `PAUSED`, or `GAME OVER` with `r  restart` and `q  quit` below it.
- The ghost piece is drawn with the piece color in a dim style using `░░`.
- Minimum terminal size is 56 columns by 24 rows. If the terminal is smaller, a single line `Need 56x24 (now WxH)` replaces the frame. The shell pauses the game once when the terminal becomes too small, drops key input while it is too small, and lifts that pause (and only that pause) when the size is sufficient again.
- Terminal resize events trigger a full redraw.
- On exit and on panic, the program leaves the alternate screen, shows the cursor and disables raw mode. A panic hook performs the restore before the default hook prints. SIGTERM and SIGHUP are not handled, because handling them needs a dependency beyond `crossterm`; Ctrl-C is a key event and takes the normal exit path.

## Command line

```
tetris [--seed <u64>] [--level <1-20>]
tetris --help
tetris --version
```

`--seed` takes a decimal `u64`; without it the seed comes from the system clock. `--level` takes an integer from 1 to 20 and is the start level; without it the start level is 1. Both options also accept the `--name=value` form. Repeating an option is an error.

`--help` prints the usage and key bindings to stdout and exits with status 0. `--version` prints `tetris <version>` (the package version) to stdout and exits with status 0. Arguments are read left to right and `--help` or `--version` takes effect as soon as it is reached, so an error after it is not seen. Both run without a terminal.

Invalid arguments (an unknown option, a stray argument, a missing or malformed value, a level outside 1 to 20, a repeated option) print `tetris: <reason>` and the usage to stderr and exit with status 2. Arguments are checked before the terminal is touched.

Otherwise, standard input and output must be a terminal; if not, the program prints one line to stderr and exits with status 1. A normal quit exits with status 0. Argument parsing is implemented without external crates.

## Testing

Unit tests live next to the code. Scenario tests in `tests/rules.rs` drive the public core API with fixed seeds and scripted inputs.

Required coverage:

- Every piece, in every rotation state, matches the shape tables.
- Rotation tests for each kick-table row, including a case that needs the last offset and a case where all offsets fail.
- The `I` piece kicks against a wall and the floor.
- The bag deals each kind exactly once per 7 pieces over at least 1000 pieces, and equal seeds give equal sequences.
- SplitMix64 matches published reference outputs for a known seed.
- Collision against walls, floor and locked cells.
- Line clears of 1, 2, 3 and 4 rows, including non-adjacent full rows in one lock.
- Gravity accumulation at levels 1, 10 and 20.
- Lock delay: start, restart on move, the 15-restart limit, cancel when the piece falls.
- Hold: first use, swap, once-per-piece limit, reset after lock.
- Scoring for line clears, soft drop and hard drop; level progression at 10, 20 and 30 lines.
- Block out and lock out end the game; `Restart` starts a clean game.
- Determinism: two games with the same seed and input script have equal views at every tick.

CI runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo build --all-targets` and `cargo test` on Linux, macOS and Windows, on pull requests and on pushes to main.

## Milestones

Each milestone is a working, tested state of the program and lands as one change.

1. Project skeleton, tetromino shapes, rotation and kick tables, with tests.
2. Bag, PRNG and board with collision, locking and line clears, with tests.
3. Game state machine: spawning, gravity, soft and hard drop, lock delay, scoring, levels, with tests.
4. Hold, next queue, ghost piece, pause, game over and restart, with tests.
5. Terminal shell: `crossterm` dependency, input mapping, fixed-timestep loop, renderer, terminal restore.
6. CI workflow, command line options and polish.
