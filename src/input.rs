//! Key event to core input mapping.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use tetris::game::Input;

/// What a key event asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// A core input.
    Input(Input),
    /// Leave the program.
    Quit,
}

/// Maps a key event to an action. Only press and repeat events are used;
/// release events and unmapped keys give `None`. Letter keys are
/// case-insensitive.
pub fn map_key(event: KeyEvent) -> Option<Action> {
    if event.kind == KeyEventKind::Release {
        return None;
    }
    let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    let input = match event.code {
        KeyCode::Esc => return Some(Action::Quit),
        KeyCode::Left => Input::Left,
        KeyCode::Right => Input::Right,
        KeyCode::Down => Input::SoftDrop,
        KeyCode::Up => Input::RotateCw,
        KeyCode::Char(c) => match c.to_ascii_lowercase() {
            'c' if ctrl => return Some(Action::Quit),
            _ if ctrl => return None,
            'a' => Input::Left,
            'd' => Input::Right,
            's' => Input::SoftDrop,
            'x' | 'w' => Input::RotateCw,
            'z' => Input::RotateCcw,
            ' ' => Input::HardDrop,
            'c' => Input::Hold,
            'p' => Input::Pause,
            'r' => Input::Restart,
            'q' => return Some(Action::Quit),
            _ => return None,
        },
        _ => return None,
    };
    Some(Action::Input(input))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventState;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn input(code: KeyCode) -> Option<Action> {
        map_key(key(code))
    }

    fn chr(c: char) -> Option<Action> {
        input(KeyCode::Char(c))
    }

    #[test]
    fn every_documented_key_maps_to_its_input() {
        let table = [
            (KeyCode::Left, Input::Left),
            (KeyCode::Char('a'), Input::Left),
            (KeyCode::Right, Input::Right),
            (KeyCode::Char('d'), Input::Right),
            (KeyCode::Down, Input::SoftDrop),
            (KeyCode::Char('s'), Input::SoftDrop),
            (KeyCode::Up, Input::RotateCw),
            (KeyCode::Char('x'), Input::RotateCw),
            (KeyCode::Char('w'), Input::RotateCw),
            (KeyCode::Char('z'), Input::RotateCcw),
            (KeyCode::Char(' '), Input::HardDrop),
            (KeyCode::Char('c'), Input::Hold),
            (KeyCode::Char('p'), Input::Pause),
            (KeyCode::Char('r'), Input::Restart),
        ];
        for (code, want) in table {
            assert_eq!(input(code), Some(Action::Input(want)), "{code:?}");
        }
    }

    #[test]
    fn quit_keys() {
        assert_eq!(chr('q'), Some(Action::Quit));
        assert_eq!(input(KeyCode::Esc), Some(Action::Quit));
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(map_key(ctrl_c), Some(Action::Quit));
    }

    #[test]
    fn plain_c_is_hold_not_quit() {
        assert_eq!(chr('c'), Some(Action::Input(Input::Hold)));
    }

    #[test]
    fn letters_are_case_insensitive() {
        assert_eq!(chr('A'), Some(Action::Input(Input::Left)));
        assert_eq!(chr('Q'), Some(Action::Quit));
        assert_eq!(chr('Z'), Some(Action::Input(Input::RotateCcw)));
    }

    #[test]
    fn other_control_combinations_are_ignored() {
        let ctrl_a = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL);
        assert_eq!(map_key(ctrl_a), None);
    }

    #[test]
    fn unmapped_keys_give_nothing() {
        assert_eq!(chr('m'), None);
        assert_eq!(input(KeyCode::Enter), None);
        assert_eq!(input(KeyCode::F(1)), None);
    }

    #[test]
    fn press_and_repeat_are_used_and_release_is_ignored() {
        let make = |kind| KeyEvent {
            code: KeyCode::Left,
            modifiers: KeyModifiers::NONE,
            kind,
            state: KeyEventState::NONE,
        };
        let left = Some(Action::Input(Input::Left));
        assert_eq!(map_key(make(KeyEventKind::Press)), left);
        assert_eq!(map_key(make(KeyEventKind::Repeat)), left);
        assert_eq!(map_key(make(KeyEventKind::Release)), None);
    }
}
