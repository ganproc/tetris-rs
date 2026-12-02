//! Tetromino shapes, rotation states and SRS wall-kick tables.
//!
//! Coordinates are `(x, y)` with `x` increasing to the right and `y`
//! increasing upward, relative to the bottom-left cell of the piece's
//! bounding box.

/// A tetromino kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    I,
    O,
    T,
    S,
    Z,
    J,
    L,
}

impl Kind {
    /// All kinds, in a fixed order.
    pub const ALL: [Kind; 7] = [
        Kind::I,
        Kind::O,
        Kind::T,
        Kind::S,
        Kind::Z,
        Kind::J,
        Kind::L,
    ];

    /// Side length of the square bounding box used for rotation.
    pub const fn box_size(self) -> i32 {
        match self {
            Kind::I => 4,
            Kind::O => 2,
            _ => 3,
        }
    }

    /// Spawn-state shape. Rows are listed top to bottom; `X` marks a cell.
    const fn spawn_rows(self) -> &'static [&'static str] {
        match self {
            Kind::I => &["....", "XXXX", "....", "...."],
            Kind::O => &["XX", "XX"],
            Kind::T => &[".X.", "XXX", "..."],
            Kind::S => &[".XX", "XX.", "..."],
            Kind::Z => &["XX.", ".XX", "..."],
            Kind::J => &["X..", "XXX", "..."],
            Kind::L => &["..X", "XXX", "..."],
        }
    }
}

/// A rotation state. `Spawn` is the state a piece spawns in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rotation {
    Spawn,
    Right,
    Reverse,
    Left,
}

impl Rotation {
    pub const ALL: [Rotation; 4] = [
        Rotation::Spawn,
        Rotation::Right,
        Rotation::Reverse,
        Rotation::Left,
    ];

    /// State after one clockwise rotation.
    pub const fn cw(self) -> Rotation {
        match self {
            Rotation::Spawn => Rotation::Right,
            Rotation::Right => Rotation::Reverse,
            Rotation::Reverse => Rotation::Left,
            Rotation::Left => Rotation::Spawn,
        }
    }

    /// State after one counterclockwise rotation.
    pub const fn ccw(self) -> Rotation {
        match self {
            Rotation::Spawn => Rotation::Left,
            Rotation::Left => Rotation::Reverse,
            Rotation::Reverse => Rotation::Right,
            Rotation::Right => Rotation::Spawn,
        }
    }

    const fn index(self) -> usize {
        match self {
            Rotation::Spawn => 0,
            Rotation::Right => 1,
            Rotation::Reverse => 2,
            Rotation::Left => 3,
        }
    }
}

/// The four cells of `kind` in `rotation`, as `(x, y)` with `y` upward,
/// relative to the bottom-left of the bounding box.
///
/// A clockwise rotation maps a cell `(c, r)` of an `n x n` box (column `c`,
/// row `r` from the top) to `(n - 1 - r, c)`. The `O` piece has the same
/// shape in every state.
pub fn cells(kind: Kind, rotation: Rotation) -> [(i32, i32); 4] {
    let n = kind.box_size();
    let mut grid: Vec<(i32, i32)> = Vec::with_capacity(4);
    for (r, row) in kind.spawn_rows().iter().enumerate() {
        for (c, ch) in row.chars().enumerate() {
            if ch == 'X' {
                grid.push((c as i32, r as i32));
            }
        }
    }
    if kind != Kind::O {
        for _ in 0..rotation.index() {
            for cell in grid.iter_mut() {
                let (c, r) = *cell;
                *cell = (n - 1 - r, c);
            }
        }
    }
    let mut out = [(0, 0); 4];
    for (slot, (c, r)) in out.iter_mut().zip(grid) {
        *slot = (c, n - 1 - r);
    }
    out
}

/// A wall-kick offset `(dx, dy)` with `y` upward.
pub type Kick = (i32, i32);

const ZERO: [Kick; 1] = [(0, 0)];

const JLSTZ_0_R: [Kick; 5] = [(0, 0), (-1, 0), (-1, 1), (0, -2), (-1, -2)];
const JLSTZ_R_0: [Kick; 5] = [(0, 0), (1, 0), (1, -1), (0, 2), (1, 2)];
const JLSTZ_R_2: [Kick; 5] = [(0, 0), (1, 0), (1, -1), (0, 2), (1, 2)];
const JLSTZ_2_R: [Kick; 5] = [(0, 0), (-1, 0), (-1, 1), (0, -2), (-1, -2)];
const JLSTZ_2_L: [Kick; 5] = [(0, 0), (1, 0), (1, 1), (0, -2), (1, -2)];
const JLSTZ_L_2: [Kick; 5] = [(0, 0), (-1, 0), (-1, -1), (0, 2), (-1, 2)];
const JLSTZ_L_0: [Kick; 5] = [(0, 0), (-1, 0), (-1, -1), (0, 2), (-1, 2)];
const JLSTZ_0_L: [Kick; 5] = [(0, 0), (1, 0), (1, 1), (0, -2), (1, -2)];

const I_0_R: [Kick; 5] = [(0, 0), (-2, 0), (1, 0), (-2, -1), (1, 2)];
const I_R_0: [Kick; 5] = [(0, 0), (2, 0), (-1, 0), (2, 1), (-1, -2)];
const I_R_2: [Kick; 5] = [(0, 0), (-1, 0), (2, 0), (-1, 2), (2, -1)];
const I_2_R: [Kick; 5] = [(0, 0), (1, 0), (-2, 0), (1, -2), (-2, 1)];
const I_2_L: [Kick; 5] = [(0, 0), (2, 0), (-1, 0), (2, 1), (-1, -2)];
const I_L_2: [Kick; 5] = [(0, 0), (-2, 0), (1, 0), (-2, -1), (1, 2)];
const I_L_0: [Kick; 5] = [(0, 0), (1, 0), (-2, 0), (1, -2), (-2, 1)];
const I_0_L: [Kick; 5] = [(0, 0), (-1, 0), (2, 0), (-1, 2), (2, -1)];

/// The SRS kick offsets tried, in order, when rotating `kind` from `from` to
/// `to`. `from` and `to` must differ by one quarter turn.
///
/// The `O` piece never kicks: it returns only `(0, 0)`.
///
/// # Panics
///
/// Panics if `to` is neither a clockwise nor a counterclockwise neighbor of
/// `from`.
pub fn kicks(kind: Kind, from: Rotation, to: Rotation) -> &'static [Kick] {
    use Rotation::*;
    if kind == Kind::O {
        return &ZERO;
    }
    let is_i = kind == Kind::I;
    match (from, to) {
        (Spawn, Right) => {
            if is_i {
                &I_0_R
            } else {
                &JLSTZ_0_R
            }
        }
        (Right, Spawn) => {
            if is_i {
                &I_R_0
            } else {
                &JLSTZ_R_0
            }
        }
        (Right, Reverse) => {
            if is_i {
                &I_R_2
            } else {
                &JLSTZ_R_2
            }
        }
        (Reverse, Right) => {
            if is_i {
                &I_2_R
            } else {
                &JLSTZ_2_R
            }
        }
        (Reverse, Left) => {
            if is_i {
                &I_2_L
            } else {
                &JLSTZ_2_L
            }
        }
        (Left, Reverse) => {
            if is_i {
                &I_L_2
            } else {
                &JLSTZ_L_2
            }
        }
        (Left, Spawn) => {
            if is_i {
                &I_L_0
            } else {
                &JLSTZ_L_0
            }
        }
        (Spawn, Left) => {
            if is_i {
                &I_0_L
            } else {
                &JLSTZ_0_L
            }
        }
        _ => panic!("rotation must be a quarter turn: {from:?} to {to:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Renders `cells` into rows top to bottom for comparison with the spec.
    fn render(kind: Kind, rotation: Rotation) -> Vec<String> {
        let n = kind.box_size();
        let set = cells(kind, rotation);
        (0..n)
            .rev()
            .map(|y| {
                (0..n)
                    .map(|x| if set.contains(&(x, y)) { 'X' } else { '.' })
                    .collect()
            })
            .collect()
    }

    fn rows(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn spawn_shapes_match_spec() {
        assert_eq!(
            render(Kind::I, Rotation::Spawn),
            rows(&["....", "XXXX", "....", "...."])
        );
        assert_eq!(render(Kind::O, Rotation::Spawn), rows(&["XX", "XX"]));
        assert_eq!(
            render(Kind::T, Rotation::Spawn),
            rows(&[".X.", "XXX", "..."])
        );
        assert_eq!(
            render(Kind::S, Rotation::Spawn),
            rows(&[".XX", "XX.", "..."])
        );
        assert_eq!(
            render(Kind::Z, Rotation::Spawn),
            rows(&["XX.", ".XX", "..."])
        );
        assert_eq!(
            render(Kind::J, Rotation::Spawn),
            rows(&["X..", "XXX", "..."])
        );
        assert_eq!(
            render(Kind::L, Rotation::Spawn),
            rows(&["..X", "XXX", "..."])
        );
    }

    #[test]
    fn i_piece_all_states() {
        assert_eq!(
            render(Kind::I, Rotation::Right),
            rows(&["..X.", "..X.", "..X.", "..X."])
        );
        assert_eq!(
            render(Kind::I, Rotation::Reverse),
            rows(&["....", "....", "XXXX", "...."])
        );
        assert_eq!(
            render(Kind::I, Rotation::Left),
            rows(&[".X..", ".X..", ".X..", ".X.."])
        );
    }

    #[test]
    fn t_piece_all_states() {
        assert_eq!(
            render(Kind::T, Rotation::Right),
            rows(&[".X.", ".XX", ".X."])
        );
        assert_eq!(
            render(Kind::T, Rotation::Reverse),
            rows(&["...", "XXX", ".X."])
        );
        assert_eq!(
            render(Kind::T, Rotation::Left),
            rows(&[".X.", "XX.", ".X."])
        );
    }

    #[test]
    fn jlsz_right_states() {
        assert_eq!(
            render(Kind::J, Rotation::Right),
            rows(&[".XX", ".X.", ".X."])
        );
        assert_eq!(
            render(Kind::L, Rotation::Right),
            rows(&[".X.", ".X.", ".XX"])
        );
        assert_eq!(
            render(Kind::S, Rotation::Right),
            rows(&[".X.", ".XX", "..X"])
        );
        assert_eq!(
            render(Kind::Z, Rotation::Right),
            rows(&["..X", ".XX", ".X."])
        );
    }

    #[test]
    fn o_piece_is_identical_in_every_state() {
        let base = cells(Kind::O, Rotation::Spawn);
        for r in Rotation::ALL {
            assert_eq!(cells(Kind::O, r), base);
        }
    }

    #[test]
    fn every_shape_has_four_distinct_cells_inside_its_box() {
        for kind in Kind::ALL {
            let n = kind.box_size();
            for r in Rotation::ALL {
                let set = cells(kind, r);
                for (i, &(x, y)) in set.iter().enumerate() {
                    assert!((0..n).contains(&x) && (0..n).contains(&y), "{kind:?} {r:?}");
                    assert!(!set[..i].contains(&(x, y)), "duplicate in {kind:?} {r:?}");
                }
            }
        }
    }

    #[test]
    fn four_clockwise_turns_return_to_spawn() {
        for kind in Kind::ALL {
            let mut r = Rotation::Spawn;
            for _ in 0..4 {
                r = r.cw();
            }
            assert_eq!(r, Rotation::Spawn, "{kind:?}");
        }
    }

    #[test]
    fn ccw_is_inverse_of_cw() {
        for r in Rotation::ALL {
            assert_eq!(r.cw().ccw(), r);
            assert_eq!(r.ccw().cw(), r);
        }
    }

    #[test]
    fn rotating_via_state_matches_cell_mapping() {
        // Rotating the Right-state cells clockwise equals the Reverse state.
        for kind in [Kind::I, Kind::T, Kind::S, Kind::Z, Kind::J, Kind::L] {
            let n = kind.box_size();
            let mut expected: Vec<(i32, i32)> = cells(kind, Rotation::Right)
                .iter()
                .map(|&(x, y)| {
                    // (x, y) y-up -> (c, r) from top -> rotate -> back to y-up
                    let (c, r) = (x, n - 1 - y);
                    let (nc, nr) = (n - 1 - r, c);
                    (nc, n - 1 - nr)
                })
                .collect();
            let mut actual = cells(kind, Rotation::Reverse).to_vec();
            expected.sort();
            actual.sort();
            assert_eq!(expected, actual, "{kind:?}");
        }
    }

    #[test]
    fn jlstz_kick_tables_match_spec() {
        use Rotation::*;
        let cases: [(Rotation, Rotation, [Kick; 5]); 8] = [
            (Spawn, Right, [(0, 0), (-1, 0), (-1, 1), (0, -2), (-1, -2)]),
            (Right, Spawn, [(0, 0), (1, 0), (1, -1), (0, 2), (1, 2)]),
            (Right, Reverse, [(0, 0), (1, 0), (1, -1), (0, 2), (1, 2)]),
            (
                Reverse,
                Right,
                [(0, 0), (-1, 0), (-1, 1), (0, -2), (-1, -2)],
            ),
            (Reverse, Left, [(0, 0), (1, 0), (1, 1), (0, -2), (1, -2)]),
            (Left, Reverse, [(0, 0), (-1, 0), (-1, -1), (0, 2), (-1, 2)]),
            (Left, Spawn, [(0, 0), (-1, 0), (-1, -1), (0, 2), (-1, 2)]),
            (Spawn, Left, [(0, 0), (1, 0), (1, 1), (0, -2), (1, -2)]),
        ];
        for kind in [Kind::T, Kind::S, Kind::Z, Kind::J, Kind::L] {
            for (from, to, expected) in cases {
                assert_eq!(
                    kicks(kind, from, to),
                    &expected,
                    "{kind:?} {from:?}->{to:?}"
                );
            }
        }
    }

    #[test]
    fn i_kick_tables_match_spec() {
        use Rotation::*;
        let cases: [(Rotation, Rotation, [Kick; 5]); 8] = [
            (Spawn, Right, [(0, 0), (-2, 0), (1, 0), (-2, -1), (1, 2)]),
            (Right, Spawn, [(0, 0), (2, 0), (-1, 0), (2, 1), (-1, -2)]),
            (Right, Reverse, [(0, 0), (-1, 0), (2, 0), (-1, 2), (2, -1)]),
            (Reverse, Right, [(0, 0), (1, 0), (-2, 0), (1, -2), (-2, 1)]),
            (Reverse, Left, [(0, 0), (2, 0), (-1, 0), (2, 1), (-1, -2)]),
            (Left, Reverse, [(0, 0), (-2, 0), (1, 0), (-2, -1), (1, 2)]),
            (Left, Spawn, [(0, 0), (1, 0), (-2, 0), (1, -2), (-2, 1)]),
            (Spawn, Left, [(0, 0), (-1, 0), (2, 0), (-1, 2), (2, -1)]),
        ];
        for (from, to, expected) in cases {
            assert_eq!(kicks(Kind::I, from, to), &expected, "{from:?}->{to:?}");
        }
    }

    #[test]
    fn kicks_start_with_zero_offset_and_reverse_transitions_negate() {
        for kind in Kind::ALL {
            for from in Rotation::ALL {
                for to in [from.cw(), from.ccw()] {
                    let forward = kicks(kind, from, to);
                    let back = kicks(kind, to, from);
                    assert_eq!(forward[0], (0, 0));
                    assert_eq!(forward.len(), back.len());
                    for (f, b) in forward.iter().zip(back) {
                        assert_eq!((f.0, f.1), (-b.0, -b.1), "{kind:?} {from:?}->{to:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn o_piece_never_kicks() {
        for from in Rotation::ALL {
            assert_eq!(kicks(Kind::O, from, from.cw()), &[(0, 0)]);
        }
    }

    #[test]
    #[should_panic]
    fn non_quarter_turn_panics() {
        kicks(Kind::T, Rotation::Spawn, Rotation::Reverse);
    }
}
