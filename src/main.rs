//! Terminal shell: reads key events, drives the fixed-timestep loop and
//! draws the core state. See `README.md` for the specification.

mod cli;
mod input;
mod render;

use std::io::{self, BufWriter, IsTerminal, Write};
use std::panic;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossterm::cursor::{Hide, Show};
use crossterm::event::{self, Event};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode, size,
};
use tetris::game::{Game, Input, Phase};

use cli::Command;
use input::{Action, map_key};
use render::{Frame, MIN_HEIGHT, MIN_WIDTH, compose, present};

/// One simulation tick: 1/60 s.
const STEP: Duration = Duration::from_nanos(16_666_666);
/// Maximum number of simulation steps per frame.
const MAX_STEPS_PER_FRAME: u32 = 5;

/// How many simulation steps are due for `elapsed` accumulated time, and the
/// time left over. At most `MAX_STEPS_PER_FRAME` steps run per frame; time
/// beyond that is dropped so a stall does not cause a burst of catch-up.
fn plan_steps(elapsed: Duration) -> (u32, Duration) {
    let whole = elapsed.as_nanos() / STEP.as_nanos();
    let steps = whole.min(u128::from(MAX_STEPS_PER_FRAME)) as u32;
    let rest = Duration::from_nanos((elapsed.as_nanos() % STEP.as_nanos()) as u64);
    (steps, rest)
}

/// Leaves the alternate screen, shows the cursor and disables raw mode.
/// Safe to call more than once.
fn restore_terminal() {
    let mut out = io::stdout();
    let _ = execute!(out, Show, LeaveAlternateScreen);
    let _ = disable_raw_mode();
}

/// Restores the terminal when dropped, including during unwinding.
struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> io::Result<TerminalGuard> {
        enable_raw_mode()?;
        let guard = TerminalGuard;
        execute!(io::stdout(), EnterAlternateScreen, Hide)?;
        Ok(guard)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

/// Restores the terminal before the default panic hook prints its message.
fn install_panic_hook() {
    let default = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        restore_terminal();
        default(info);
    }));
}

fn clock_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
}

/// The inputs to give the core for this frame's first step. While the
/// terminal is too small the game is paused (once) and key input is dropped;
/// when it is large enough again, a pause made by the shell is lifted.
fn gate_inputs(
    mut inputs: Vec<Input>,
    big_enough: bool,
    phase: Phase,
    auto_paused: &mut bool,
) -> Vec<Input> {
    if !big_enough {
        inputs.clear();
        if phase == Phase::Playing && !*auto_paused {
            inputs.push(Input::Pause);
            *auto_paused = true;
        }
    } else if *auto_paused {
        *auto_paused = false;
        if phase == Phase::Paused {
            inputs.insert(0, Input::Pause);
        }
    }
    inputs
}

fn run(seed: u64, level: u32) -> io::Result<()> {
    let _guard = TerminalGuard::enter()?;
    let mut out = BufWriter::new(io::stdout());
    let mut game = Game::new(seed, level);
    let (mut width, mut height) = size()?;
    let mut previous: Option<Frame> = None;
    let mut pending: Vec<Input> = Vec::new();
    let mut auto_paused = false;
    let mut accumulated = Duration::ZERO;
    let mut last = Instant::now();
    let mut dirty = true;

    loop {
        if dirty {
            let frame = compose(&game.view(), width, height);
            present(&mut out, previous.as_ref(), &frame)?;
            previous = Some(frame);
            dirty = false;
        }

        let wait = STEP.saturating_sub(accumulated);
        if event::poll(wait)? {
            loop {
                match event::read()? {
                    Event::Key(key) => match map_key(key) {
                        Some(Action::Quit) => return Ok(()),
                        Some(Action::Input(input)) => pending.push(input),
                        None => {}
                    },
                    Event::Resize(w, h) => {
                        width = w;
                        height = h;
                        previous = None;
                        dirty = true;
                    }
                    _ => {}
                }
                if !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }

        let now = Instant::now();
        accumulated += now - last;
        last = now;
        let (steps, rest) = plan_steps(accumulated);
        accumulated = if steps > 0 { rest } else { accumulated };
        if steps > 0 {
            let big = width >= MIN_WIDTH && height >= MIN_HEIGHT;
            let inputs = gate_inputs(
                std::mem::take(&mut pending),
                big,
                game.view().phase,
                &mut auto_paused,
            );
            game.tick(&inputs);
            for _ in 1..steps {
                game.tick(&[]);
            }
            dirty = true;
        }
    }
}

fn main() -> ExitCode {
    let (seed, level) = match cli::parse(std::env::args().skip(1)) {
        Ok(Command::Help) => {
            println!("{}", cli::HELP);
            return ExitCode::SUCCESS;
        }
        Ok(Command::Version) => {
            println!("tetris {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Ok(Command::Run { seed, level }) => (seed.unwrap_or_else(clock_seed), level),
        Err(message) => {
            eprintln!("tetris: {message}");
            eprintln!("{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
        eprintln!("tetris: standard input and output must be a terminal");
        return ExitCode::FAILURE;
    }
    install_panic_hook();
    let result = run(seed, level);
    restore_terminal();
    let _ = io::stdout().flush();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("tetris: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_step_is_one_sixtieth_of_a_second() {
        let per_second = Duration::from_secs(1).as_nanos() / STEP.as_nanos();
        assert_eq!(per_second, 60);
    }

    #[test]
    fn less_than_one_step_runs_nothing() {
        let (steps, rest) = plan_steps(STEP - Duration::from_nanos(1));
        assert_eq!(steps, 0);
        assert_eq!(rest, STEP - Duration::from_nanos(1));
    }

    #[test]
    fn whole_steps_are_run_and_the_remainder_is_kept() {
        let (steps, rest) = plan_steps(STEP * 3 + Duration::from_millis(5));
        assert_eq!(steps, 3);
        assert_eq!(rest, Duration::from_millis(5));
    }

    #[test]
    fn catch_up_is_limited_to_five_steps_and_the_backlog_is_dropped() {
        let (steps, rest) = plan_steps(Duration::from_secs(2));
        assert_eq!(steps, MAX_STEPS_PER_FRAME);
        assert!(rest < STEP);
        let (steps, _) = plan_steps(STEP * 5);
        assert_eq!(steps, 5);
        let (steps, _) = plan_steps(STEP * 6);
        assert_eq!(steps, 5);
    }

    #[test]
    fn a_small_terminal_pauses_once_and_drops_key_input() {
        let mut auto = false;
        let out = gate_inputs(vec![Input::Left], false, Phase::Playing, &mut auto);
        assert_eq!(out, vec![Input::Pause]);
        assert!(auto);
        let out = gate_inputs(vec![Input::Left], false, Phase::Paused, &mut auto);
        assert!(out.is_empty());
    }

    #[test]
    fn growing_the_terminal_lifts_only_the_pause_the_shell_made() {
        let mut auto = true;
        let out = gate_inputs(vec![Input::Left], true, Phase::Paused, &mut auto);
        assert_eq!(out, vec![Input::Pause, Input::Left]);
        assert!(!auto);
        // A pause the player made stays.
        let mut auto = false;
        let out = gate_inputs(vec![], true, Phase::Paused, &mut auto);
        assert!(out.is_empty());
    }

    #[test]
    fn a_game_over_is_not_paused_by_a_small_terminal() {
        let mut auto = false;
        let out = gate_inputs(vec![], false, Phase::GameOver, &mut auto);
        assert!(out.is_empty());
        assert!(!auto);
    }

    #[test]
    fn the_same_game_through_the_shell_gate_matches_the_core() {
        // Inputs given while large enough reach the core unchanged.
        let mut auto = false;
        let inputs = gate_inputs(
            vec![Input::Left, Input::HardDrop],
            true,
            Phase::Playing,
            &mut auto,
        );
        assert_eq!(inputs, vec![Input::Left, Input::HardDrop]);
    }
}
