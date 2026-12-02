//! The playfield grid: collision, locking and line clearing.

use crate::piece::{Kind, Rotation, cells};

/// Playfield width in columns.
pub const WIDTH: usize = 10;
/// Playfield height in rows: 20 visible plus a 20-row hidden buffer.
pub const HEIGHT: usize = 40;
/// Rows `0..VISIBLE_HEIGHT` are visible.
pub const VISIBLE_HEIGHT: usize = 20;

/// The grid of locked cells. `(x, y)` has `x` to the right and `y` upward;
/// row 0 is the bottom row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Board {
    cells: [[Option<Kind>; WIDTH]; HEIGHT],
}

impl Default for Board {
    fn default() -> Board {
        Board::new()
    }
}

impl Board {
    pub const fn new() -> Board {
        Board {
            cells: [[None; WIDTH]; HEIGHT],
        }
    }

    /// The kind locked at `(x, y)`, or `None` if the cell is empty or outside
    /// the playfield.
    pub fn get(&self, x: i32, y: i32) -> Option<Kind> {
        if Self::in_bounds(x, y) {
            self.cells[y as usize][x as usize]
        } else {
            None
        }
    }

    /// Sets or clears one cell. Cells outside the playfield are ignored.
    pub fn set(&mut self, x: i32, y: i32, cell: Option<Kind>) {
        if Self::in_bounds(x, y) {
            self.cells[y as usize][x as usize] = cell;
        }
    }

    /// Whether `(x, y)` lies inside the playfield.
    pub fn in_bounds(x: i32, y: i32) -> bool {
        (0..WIDTH as i32).contains(&x) && (0..HEIGHT as i32).contains(&y)
    }

    /// Whether `(x, y)` is inside the playfield and holds no locked cell.
    pub fn is_free(&self, x: i32, y: i32) -> bool {
        Self::in_bounds(x, y) && self.cells[y as usize][x as usize].is_none()
    }

    /// Absolute cells of a piece whose bounding box has its bottom-left
    /// corner at `(x, y)`.
    pub fn piece_cells(kind: Kind, rotation: Rotation, x: i32, y: i32) -> [(i32, i32); 4] {
        cells(kind, rotation).map(|(dx, dy)| (x + dx, y + dy))
    }

    /// Whether the piece overlaps a locked cell or leaves the playfield
    /// through a wall, the floor or the ceiling.
    pub fn collides(&self, kind: Kind, rotation: Rotation, x: i32, y: i32) -> bool {
        Self::piece_cells(kind, rotation, x, y)
            .iter()
            .any(|&(cx, cy)| !self.is_free(cx, cy))
    }

    /// Whether the piece cannot move down one row.
    pub fn is_resting(&self, kind: Kind, rotation: Rotation, x: i32, y: i32) -> bool {
        self.collides(kind, rotation, x, y - 1)
    }

    /// Writes the piece into the grid. Returns `false` and leaves the board
    /// unchanged if the piece collides.
    pub fn lock(&mut self, kind: Kind, rotation: Rotation, x: i32, y: i32) -> bool {
        if self.collides(kind, rotation, x, y) {
            return false;
        }
        for (cx, cy) in Self::piece_cells(kind, rotation, x, y) {
            self.cells[cy as usize][cx as usize] = Some(kind);
        }
        true
    }

    /// Whether every cell of row `y` is filled.
    pub fn is_row_full(&self, y: usize) -> bool {
        self.cells[y].iter().all(Option::is_some)
    }

    /// Removes every full row from row 0 to row 39 and drops the rows above
    /// by the number of rows removed below them. Returns the number removed.
    pub fn clear_lines(&mut self) -> u32 {
        let mut write = 0;
        for read in 0..HEIGHT {
            if !self.is_row_full(read) {
                if write != read {
                    self.cells[write] = self.cells[read];
                }
                write += 1;
            }
        }
        let removed = HEIGHT - write;
        for row in &mut self.cells[write..] {
            *row = [None; WIDTH];
        }
        removed as u32
    }

    /// Whether the whole playfield is empty.
    pub fn is_empty(&self) -> bool {
        self.cells.iter().flatten().all(Option::is_none)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill_row(board: &mut Board, y: usize, gap: Option<usize>) {
        for (x, cell) in board.cells[y].iter_mut().enumerate() {
            if Some(x) != gap {
                *cell = Some(Kind::T);
            }
        }
    }

    #[test]
    fn new_board_is_empty() {
        let board = Board::new();
        assert!(board.is_empty());
        assert_eq!(board.get(0, 0), None);
        assert!(board.is_free(9, 39));
    }

    #[test]
    fn set_writes_and_clears_a_cell_and_ignores_outside_cells() {
        let mut board = Board::new();
        board.set(3, 4, Some(Kind::S));
        assert_eq!(board.get(3, 4), Some(Kind::S));
        board.set(3, 4, None);
        assert!(board.is_empty());
        board.set(-1, 0, Some(Kind::S));
        board.set(0, 40, Some(Kind::S));
        assert!(board.is_empty());
    }

    #[test]
    fn bounds() {
        assert!(Board::in_bounds(0, 0));
        assert!(Board::in_bounds(9, 39));
        assert!(!Board::in_bounds(-1, 0));
        assert!(!Board::in_bounds(10, 0));
        assert!(!Board::in_bounds(0, -1));
        assert!(!Board::in_bounds(0, 40));
        assert!(!Board::new().is_free(-1, 5));
    }

    #[test]
    fn piece_cells_are_offset_by_the_box_corner() {
        let rel = cells(Kind::T, Rotation::Spawn);
        let abs = Board::piece_cells(Kind::T, Rotation::Spawn, 3, 21);
        for (r, a) in rel.iter().zip(abs.iter()) {
            assert_eq!((r.0 + 3, r.1 + 21), *a);
        }
    }

    #[test]
    fn collides_with_walls_floor_and_ceiling() {
        let board = Board::new();
        // T spawn occupies (0,1) (1,1) (2,1) (1,2) relative to its box.
        assert!(!board.collides(Kind::T, Rotation::Spawn, 0, 0));
        assert!(board.collides(Kind::T, Rotation::Spawn, -1, 0)); // left wall
        assert!(board.collides(Kind::T, Rotation::Spawn, 8, 0)); // right wall
        assert!(!board.collides(Kind::T, Rotation::Spawn, 7, 0));
        assert!(board.collides(Kind::T, Rotation::Spawn, 3, -2)); // floor
        assert!(!board.collides(Kind::T, Rotation::Spawn, 3, -1));
        assert!(board.collides(Kind::T, Rotation::Spawn, 3, 38)); // ceiling
        assert!(!board.collides(Kind::T, Rotation::Spawn, 3, 37));
    }

    #[test]
    fn collides_with_locked_cells() {
        let mut board = Board::new();
        assert!(board.lock(Kind::O, Rotation::Spawn, 4, 0));
        assert!(board.collides(Kind::O, Rotation::Spawn, 4, 0));
        assert!(board.collides(Kind::O, Rotation::Spawn, 5, 1));
        assert!(!board.collides(Kind::O, Rotation::Spawn, 6, 0));
        assert!(!board.collides(Kind::O, Rotation::Spawn, 4, 2));
    }

    #[test]
    fn resting_on_floor_and_on_stack() {
        let mut board = Board::new();
        assert!(board.is_resting(Kind::O, Rotation::Spawn, 4, 0));
        assert!(!board.is_resting(Kind::O, Rotation::Spawn, 4, 1));
        board.lock(Kind::O, Rotation::Spawn, 4, 0);
        assert!(board.is_resting(Kind::O, Rotation::Spawn, 4, 2));
        assert!(!board.is_resting(Kind::O, Rotation::Spawn, 4, 3));
    }

    #[test]
    fn lock_writes_the_kind_into_four_cells() {
        let mut board = Board::new();
        assert!(board.lock(Kind::J, Rotation::Spawn, 0, 0));
        let filled = (0..HEIGHT as i32)
            .flat_map(|y| (0..WIDTH as i32).map(move |x| (x, y)))
            .filter(|&(x, y)| board.get(x, y) == Some(Kind::J))
            .count();
        assert_eq!(filled, 4);
        assert_eq!(board.get(0, 1), Some(Kind::J));
    }

    #[test]
    fn lock_refuses_a_colliding_piece_and_changes_nothing() {
        let mut board = Board::new();
        board.lock(Kind::O, Rotation::Spawn, 4, 0);
        let before = board.clone();
        assert!(!board.lock(Kind::T, Rotation::Spawn, 4, 0));
        assert!(!board.lock(Kind::T, Rotation::Spawn, -1, 0));
        assert_eq!(board, before);
    }

    #[test]
    fn clear_with_no_full_rows_changes_nothing() {
        let mut board = Board::new();
        fill_row(&mut board, 0, Some(3));
        let before = board.clone();
        assert_eq!(board.clear_lines(), 0);
        assert_eq!(board, before);
    }

    #[test]
    fn clears_one_row_and_drops_the_rows_above() {
        let mut board = Board::new();
        fill_row(&mut board, 0, None);
        board.cells[1][2] = Some(Kind::S);
        assert_eq!(board.clear_lines(), 1);
        assert_eq!(board.get(2, 0), Some(Kind::S));
        assert!(!board.is_row_full(0));
        assert_eq!(board.get(2, 1), None);
    }

    #[test]
    fn clears_two_three_and_four_adjacent_rows() {
        for n in 2..=4usize {
            let mut board = Board::new();
            for y in 0..n {
                fill_row(&mut board, y, None);
            }
            board.cells[n][5] = Some(Kind::Z);
            assert_eq!(board.clear_lines(), n as u32);
            assert_eq!(board.get(5, 0), Some(Kind::Z));
            let count = (0..HEIGHT as i32)
                .flat_map(|y| (0..WIDTH as i32).map(move |x| (x, y)))
                .filter(|&(x, y)| board.get(x, y).is_some())
                .count();
            assert_eq!(count, 1);
        }
    }

    #[test]
    fn clears_non_adjacent_full_rows_in_one_pass() {
        let mut board = Board::new();
        fill_row(&mut board, 0, None);
        fill_row(&mut board, 1, Some(0)); // partial, survives
        fill_row(&mut board, 2, None);
        fill_row(&mut board, 3, Some(9)); // partial, survives
        fill_row(&mut board, 4, None);
        assert_eq!(board.clear_lines(), 3);
        // The two partial rows fall to rows 0 and 1 and keep their order.
        assert_eq!(board.get(0, 0), None);
        assert_eq!(board.get(9, 0), Some(Kind::T));
        assert_eq!(board.get(9, 1), None);
        assert_eq!(board.get(0, 1), Some(Kind::T));
        assert!(!board.is_row_full(0) && !board.is_row_full(1));
        assert!((2..HEIGHT).all(|y| (0..WIDTH as i32).all(|x| board.get(x, y as i32).is_none())));
    }

    #[test]
    fn clears_full_rows_in_the_hidden_buffer() {
        let mut board = Board::new();
        fill_row(&mut board, 39, None);
        fill_row(&mut board, 25, None);
        board.cells[30][1] = Some(Kind::L);
        assert_eq!(board.clear_lines(), 2);
        assert_eq!(board.get(1, 29), Some(Kind::L));
        assert_eq!(board.get(1, 30), None);
        assert!((38..HEIGHT).all(|y| !board.is_row_full(y)));
    }

    #[test]
    fn locking_an_i_piece_completes_a_row() {
        let mut board = Board::new();
        fill_row(&mut board, 0, None);
        board.cells[0][3] = None;
        board.cells[0][4] = None;
        board.cells[0][5] = None;
        board.cells[0][6] = None;
        // The spawn-state I has its cells on row 2 of its box, so a box at
        // y = -2 puts them on row 0.
        assert!(board.lock(Kind::I, Rotation::Spawn, 3, -2));
        assert_eq!(board.clear_lines(), 1);
        assert!(board.is_empty());
    }
}
