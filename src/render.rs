//! Frame composition and terminal drawing.
//!
//! A frame is a grid of cells (character, foreground, background). The
//! renderer composes a whole frame from a core [`View`] and writes only the
//! cells that changed since the previous frame.

use std::io::{self, Write};

use crossterm::cursor::MoveTo;
use crossterm::queue;
use crossterm::style::{
    Attribute, Color, Print, ResetColor, SetAttribute, SetBackgroundColor, SetForegroundColor,
};
use crossterm::terminal::{Clear, ClearType};
use tetris::board::{VISIBLE_HEIGHT, WIDTH};
use tetris::game::{Phase, QUEUE_LEN, View};
use tetris::piece::{Kind, Rotation, cells};

/// Minimum terminal size.
pub const MIN_WIDTH: u16 = 56;
pub const MIN_HEIGHT: u16 = 24;

/// Playfield box position and size inside the 56x24 layout area.
const FIELD_X: u16 = 13;
const FIELD_Y: u16 = 1;
const FIELD_W: u16 = (WIDTH as u16) * 2 + 2;
const FIELD_H: u16 = VISIBLE_HEIGHT as u16 + 2;
/// Hold and next panels.
const HOLD_X: u16 = 0;
const NEXT_X: u16 = 36;
const PANEL_W: u16 = 12;

/// One terminal cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    pub dim: bool,
}

impl Cell {
    pub const BLANK: Cell = Cell {
        ch: ' ',
        fg: Color::Reset,
        bg: Color::Reset,
        dim: false,
    };
}

/// A grid of cells with a fixed size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    width: u16,
    height: u16,
    cells: Vec<Cell>,
}

impl Frame {
    pub fn new(width: u16, height: u16) -> Frame {
        Frame {
            width,
            height,
            cells: vec![Cell::BLANK; width as usize * height as usize],
        }
    }

    pub fn get(&self, x: u16, y: u16) -> Cell {
        self.cells[y as usize * self.width as usize + x as usize]
    }

    /// Sets a cell. Positions outside the frame are ignored.
    pub fn set(&mut self, x: u16, y: u16, cell: Cell) {
        if x < self.width && y < self.height {
            let i = y as usize * self.width as usize + x as usize;
            self.cells[i] = cell;
        }
    }

    /// Writes `text` starting at `(x, y)`, clipped to the frame.
    pub fn put_str(&mut self, x: u16, y: u16, text: &str, fg: Color, dim: bool) {
        for (i, ch) in text.chars().enumerate() {
            let cell = Cell {
                ch,
                fg,
                bg: Color::Reset,
                dim,
            };
            self.set(x.saturating_add(i as u16), y, cell);
        }
    }

    /// The characters of each row, for tests.
    #[cfg(test)]
    pub fn lines(&self) -> Vec<String> {
        (0..self.height)
            .map(|y| (0..self.width).map(|x| self.get(x, y).ch).collect())
            .collect()
    }
}

/// The color of a piece kind.
pub fn kind_color(kind: Kind) -> Color {
    match kind {
        Kind::I => Color::Cyan,
        Kind::O => Color::Yellow,
        Kind::T => Color::Magenta,
        Kind::S => Color::Green,
        Kind::Z => Color::Red,
        Kind::J => Color::Blue,
        Kind::L => Color::AnsiValue(208),
    }
}

/// Whether a terminal of this size can show the game.
pub fn is_large_enough(width: u16, height: u16) -> bool {
    width >= MIN_WIDTH && height >= MIN_HEIGHT
}

/// Composes the frame for `view` on a terminal of `width` x `height`. If the
/// terminal is too small, the frame holds a single line with the required size.
pub fn compose(view: &View, width: u16, height: u16) -> Frame {
    let mut frame = Frame::new(width, height);
    if !is_large_enough(width, height) {
        let msg = format!("Need {MIN_WIDTH}x{MIN_HEIGHT} (now {width}x{height})");
        frame.put_str(0, 0, &msg, Color::Reset, false);
        return frame;
    }
    let ox = (width - MIN_WIDTH) / 2;
    let oy = (height - MIN_HEIGHT) / 2;
    let mut layer = Layer {
        frame: &mut frame,
        ox,
        oy,
    };
    layer.draw_hold(view);
    layer.draw_field(view);
    layer.draw_next(view);
    layer.draw_stats(view);
    frame
}

/// Draws in layout coordinates, offset into the frame.
struct Layer<'a> {
    frame: &'a mut Frame,
    ox: u16,
    oy: u16,
}

impl Layer<'_> {
    fn text(&mut self, x: u16, y: u16, text: &str, fg: Color, dim: bool) {
        self.frame.put_str(self.ox + x, self.oy + y, text, fg, dim);
    }

    fn cell(&mut self, x: u16, y: u16, ch: char, fg: Color, dim: bool) {
        let cell = Cell {
            ch,
            fg,
            bg: Color::Reset,
            dim,
        };
        self.frame.set(self.ox + x, self.oy + y, cell);
    }

    fn border(&mut self, x: u16, y: u16, w: u16, h: u16) {
        let grey = Color::DarkGrey;
        for dx in 1..w - 1 {
            self.cell(x + dx, y, '─', grey, false);
            self.cell(x + dx, y + h - 1, '─', grey, false);
        }
        for dy in 1..h - 1 {
            self.cell(x, y + dy, '│', grey, false);
            self.cell(x + w - 1, y + dy, '│', grey, false);
        }
        self.cell(x, y, '┌', grey, false);
        self.cell(x + w - 1, y, '┐', grey, false);
        self.cell(x, y + h - 1, '└', grey, false);
        self.cell(x + w - 1, y + h - 1, '┘', grey, false);
    }

    /// Draws a piece in its spawn state with the top-left of its tight
    /// bounding box at `(x, y)`; each piece cell is two columns wide.
    fn preview(&mut self, kind: Kind, x: u16, y: u16, dim: bool) {
        let shape = cells(kind, Rotation::Spawn);
        let min_x = shape.iter().map(|c| c.0).min().unwrap_or(0);
        let max_y = shape.iter().map(|c| c.1).max().unwrap_or(0);
        for (cx, cy) in shape {
            let col = x + ((cx - min_x) as u16) * 2;
            let row = y + (max_y - cy) as u16;
            self.cell(col, row, '█', kind_color(kind), dim);
            self.cell(col + 1, row, '█', kind_color(kind), dim);
        }
    }

    /// Width in columns and height in rows of a piece preview.
    fn preview_size(kind: Kind) -> (u16, u16) {
        let shape = cells(kind, Rotation::Spawn);
        let min_x = shape.iter().map(|c| c.0).min().unwrap_or(0);
        let max_x = shape.iter().map(|c| c.0).max().unwrap_or(0);
        let min_y = shape.iter().map(|c| c.1).min().unwrap_or(0);
        let max_y = shape.iter().map(|c| c.1).max().unwrap_or(0);
        (((max_x - min_x + 1) as u16) * 2, (max_y - min_y + 1) as u16)
    }

    fn draw_hold(&mut self, view: &View) {
        self.text(HOLD_X, FIELD_Y, "HOLD", Color::Reset, false);
        self.border(HOLD_X, FIELD_Y + 1, PANEL_W, 6);
        if let Some(kind) = view.hold {
            let (w, h) = Self::preview_size(kind);
            let x = HOLD_X + 1 + (PANEL_W - 2 - w) / 2;
            let y = FIELD_Y + 2 + (4 - h) / 2;
            self.preview(kind, x, y, !view.hold_available);
        }
    }

    fn draw_next(&mut self, view: &View) {
        self.text(NEXT_X, FIELD_Y, "NEXT", Color::Reset, false);
        self.border(NEXT_X, FIELD_Y + 1, PANEL_W, 3 * QUEUE_LEN as u16 + 1);
        for (i, &kind) in view.next.iter().enumerate() {
            let (w, _) = Self::preview_size(kind);
            let x = NEXT_X + 1 + (PANEL_W - 2 - w) / 2;
            let y = FIELD_Y + 2 + 3 * i as u16;
            self.preview(kind, x, y, false);
        }
    }

    fn draw_stats(&mut self, view: &View) {
        let y = FIELD_Y + 3 * QUEUE_LEN as u16 + 3;
        self.text(
            NEXT_X,
            y,
            &format!("SCORE {}", view.score),
            Color::Reset,
            false,
        );
        self.text(
            NEXT_X,
            y + 1,
            &format!("LEVEL {}", view.level),
            Color::Reset,
            false,
        );
        self.text(
            NEXT_X,
            y + 2,
            &format!("LINES {}", view.lines),
            Color::Reset,
            false,
        );
    }

    fn draw_field(&mut self, view: &View) {
        self.border(FIELD_X, FIELD_Y, FIELD_W, FIELD_H);
        let inner_x = FIELD_X + 1;
        let inner_y = FIELD_Y + 1;
        let screen_row = |y: i32| inner_y + (VISIBLE_HEIGHT as i32 - 1 - y) as u16;
        if view.phase != Phase::Playing {
            self.draw_overlay(view.phase, inner_x, inner_y);
            return;
        }
        let is_visible = |&(x, y): &(i32, i32)| {
            (0..WIDTH as i32).contains(&x) && (0..VISIBLE_HEIGHT as i32).contains(&y)
        };
        let active_cells: Vec<(i32, i32)> =
            view.active.map(|a| a.cells.to_vec()).unwrap_or_default();
        let ghost_cells: Vec<(i32, i32)> = view.ghost.map(|g| g.to_vec()).unwrap_or_default();
        for y in 0..VISIBLE_HEIGHT as i32 {
            for x in 0..WIDTH as i32 {
                let col = inner_x + x as u16 * 2;
                let row = screen_row(y);
                let locked = view.rows[y as usize][x as usize];
                let (ch, color, dim) = if let Some(kind) = locked {
                    ('█', kind_color(kind), false)
                } else if active_cells.contains(&(x, y)) {
                    let kind = view.active.map(|a| a.kind).unwrap_or(Kind::I);
                    ('█', kind_color(kind), false)
                } else if ghost_cells.contains(&(x, y)) {
                    let kind = view.active.map(|a| a.kind).unwrap_or(Kind::I);
                    ('░', kind_color(kind), true)
                } else {
                    // Empty cells render as a dim "· ".
                    self.cell(col, row, '·', Color::DarkGrey, true);
                    self.cell(col + 1, row, ' ', Color::DarkGrey, true);
                    continue;
                };
                self.cell(col, row, ch, color, dim);
                self.cell(col + 1, row, ch, color, dim);
            }
        }
        debug_assert!(
            active_cells
                .iter()
                .all(|c| is_visible(c) || c.1 >= VISIBLE_HEIGHT as i32)
        );
    }

    /// Blanks the playfield and shows a message in its middle.
    fn draw_overlay(&mut self, phase: Phase, inner_x: u16, inner_y: u16) {
        let inner_w = WIDTH as u16 * 2;
        let lines: &[&str] = match phase {
            Phase::Paused => &["PAUSED"],
            _ => &["GAME OVER", "", "r  restart", "q  quit"],
        };
        let top = inner_y + (VISIBLE_HEIGHT as u16 - lines.len() as u16) / 2;
        for (i, line) in lines.iter().enumerate() {
            let x = inner_x + (inner_w - line.chars().count() as u16) / 2;
            self.text(x, top + i as u16, line, Color::Reset, false);
        }
    }
}

/// A run of changed cells on one row, starting at column `x`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub x: u16,
    pub y: u16,
    pub cells: Vec<Cell>,
}

/// The cells of `next` that differ from `prev`, as runs per row. Without a
/// previous frame of the same size, every cell counts as changed.
pub fn changed_runs(prev: Option<&Frame>, next: &Frame) -> Vec<Run> {
    let prev = prev.filter(|p| p.width == next.width && p.height == next.height);
    let mut runs: Vec<Run> = Vec::new();
    for y in 0..next.height {
        let mut current: Option<Run> = None;
        for x in 0..next.width {
            let cell = next.get(x, y);
            let changed = prev.is_none_or(|p| p.get(x, y) != cell);
            match (changed, current.as_mut()) {
                (true, Some(run)) => run.cells.push(cell),
                (true, None) => {
                    current = Some(Run {
                        x,
                        y,
                        cells: vec![cell],
                    })
                }
                (false, _) => runs.extend(current.take()),
            }
        }
        runs.extend(current.take());
    }
    runs
}

/// Writes the changes from `prev` to `next` and flushes. A missing or
/// differently sized `prev` clears the screen first and redraws everything.
pub fn present<W: Write>(out: &mut W, prev: Option<&Frame>, next: &Frame) -> io::Result<()> {
    let same_size = prev.is_some_and(|p| p.width == next.width && p.height == next.height);
    if !same_size {
        queue!(
            out,
            ResetColor,
            SetAttribute(Attribute::Reset),
            Clear(ClearType::All)
        )?;
    }
    let mut style: Option<(Color, Color, bool)> = None;
    for run in changed_runs(prev, next) {
        queue!(out, MoveTo(run.x, run.y))?;
        for cell in &run.cells {
            let wanted = (cell.fg, cell.bg, cell.dim);
            if style != Some(wanted) {
                queue!(
                    out,
                    SetAttribute(Attribute::Reset),
                    SetForegroundColor(cell.fg),
                    SetBackgroundColor(cell.bg)
                )?;
                if cell.dim {
                    queue!(out, SetAttribute(Attribute::Dim))?;
                }
                style = Some(wanted);
            }
            queue!(out, Print(cell.ch))?;
        }
    }
    queue!(out, ResetColor, SetAttribute(Attribute::Reset))?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tetris::game::{Game, Input};

    fn view_of(seed: u64) -> View {
        Game::new(seed, 1).view()
    }

    fn big(view: &View) -> Frame {
        compose(view, MIN_WIDTH, MIN_HEIGHT)
    }

    #[test]
    fn too_small_terminal_shows_one_line_with_the_required_size() {
        let view = view_of(1);
        for (w, h) in [(55, 24), (56, 23), (20, 5)] {
            let lines = compose(&view, w, h).lines();
            assert!(lines[0].starts_with("Need 56x24"), "{}", lines[0]);
            assert!(lines[1..].iter().all(|l| l.trim().is_empty()));
        }
        let wide = compose(&view, 55, 24).lines();
        assert_eq!(wide[0].trim_end(), "Need 56x24 (now 55x24)");
    }

    #[test]
    fn minimum_size_is_large_enough() {
        assert!(is_large_enough(56, 24));
        assert!(!is_large_enough(55, 24));
        assert!(!is_large_enough(56, 23));
    }

    #[test]
    fn the_playfield_has_a_box_border_and_twenty_rows() {
        let frame = big(&view_of(1));
        let lines = frame.lines();
        let top: String = lines[1].chars().skip(13).take(22).collect();
        let bottom: String = lines[22].chars().skip(13).take(22).collect();
        assert_eq!(top, format!("┌{}┐", "─".repeat(20)));
        assert_eq!(bottom, format!("└{}┘", "─".repeat(20)));
        for row in &lines[2..22] {
            let chars: Vec<char> = row.chars().collect();
            assert_eq!(chars[13], '│');
            assert_eq!(chars[34], '│');
        }
    }

    #[test]
    fn empty_cells_are_dim_dots() {
        let frame = big(&view_of(1));
        // Bottom-left cell of the playfield: row 21, column 14.
        let c = frame.get(14, 21);
        assert_eq!(c.ch, '·');
        assert!(c.dim);
        assert_eq!(frame.get(15, 21).ch, ' ');
    }

    #[test]
    fn the_active_piece_is_drawn_with_two_columns_per_cell() {
        let view = view_of(1);
        let active = view.active.unwrap();
        let frame = big(&view);
        for &(x, y) in &active.cells {
            if (0..20).contains(&y) {
                let col = 14 + x as u16 * 2;
                let row = 21 - y as u16;
                for dx in 0..2 {
                    let cell = frame.get(col + dx, row);
                    assert_eq!(cell.ch, '█');
                    assert_eq!(cell.fg, kind_color(active.kind));
                    assert!(!cell.dim);
                }
            }
        }
    }

    #[test]
    fn locked_cells_and_a_dim_ghost_are_drawn() {
        let mut game = Game::new(1, 1);
        game.tick(&[Input::HardDrop]);
        let view = game.view();
        let frame = big(&view);
        let ghost = view.ghost.unwrap();
        for &(x, y) in &ghost {
            let cell = frame.get(14 + x as u16 * 2, 21 - y as u16);
            assert_eq!(cell.ch, '░');
            assert!(cell.dim);
        }
        let locked: Vec<(usize, usize)> = (0..20)
            .flat_map(|y| (0..10).map(move |x| (x, y)))
            .filter(|&(x, y)| view.rows[y][x].is_some())
            .collect();
        assert_eq!(locked.len(), 4);
        for (x, y) in locked {
            let cell = frame.get(14 + x as u16 * 2, 21 - y as u16);
            assert_eq!(cell.ch, '█');
            assert!(!cell.dim);
        }
    }

    #[test]
    fn the_ghost_never_covers_the_active_piece() {
        // A piece resting on the floor has its ghost on top of itself; the
        // active piece must win.
        let mut game = Game::new(1, 20);
        game.tick(&[]);
        let view = game.view();
        assert_eq!(view.ghost, view.active.map(|a| a.cells));
        let frame = big(&view);
        for &(x, y) in &view.active.unwrap().cells {
            assert_eq!(frame.get(14 + x as u16 * 2, 21 - y as u16).ch, '█');
        }
    }

    #[test]
    fn hold_next_and_stats_panels() {
        let mut game = Game::new(5, 3);
        game.tick(&[Input::Hold]);
        let view = game.view();
        let lines = big(&view).lines();
        assert!(lines[1].starts_with("HOLD"));
        assert!(lines[1].contains("NEXT"));
        let joined = lines.join("\n");
        assert!(joined.contains("SCORE 0"));
        assert!(joined.contains("LEVEL 3"));
        assert!(joined.contains("LINES 0"));
        // The held piece shows in the hold box; it is dim while hold is used.
        let frame = big(&view);
        let held_cells: Vec<Cell> = (1..11)
            .flat_map(|x| (3..7).map(move |y| (x, y)))
            .map(|(x, y)| frame.get(x, y))
            .filter(|c| c.ch == '█')
            .collect();
        assert_eq!(held_cells.len(), 8);
        assert!(held_cells.iter().all(|c| c.dim));
        // Five previews in the next box.
        let next_cells = (37..47)
            .flat_map(|x| (3..17).map(move |y| (x, y)))
            .filter(|&(x, y)| frame.get(x, y).ch == '█')
            .count();
        assert_eq!(next_cells, 5 * 8);
    }

    #[test]
    fn an_empty_hold_box_is_blank() {
        let frame = big(&view_of(2));
        let count = (1..11)
            .flat_map(|x| (3..7).map(move |y| (x, y)))
            .filter(|&(x, y)| frame.get(x, y).ch != ' ')
            .count();
        assert_eq!(count, 0);
    }

    #[test]
    fn pause_and_game_over_show_a_message_instead_of_the_board() {
        let mut game = Game::new(1, 1);
        game.tick(&[Input::Pause]);
        let joined = big(&game.view()).lines().join("\n");
        assert!(joined.contains("PAUSED"));
        // The board is hidden: no empty-cell dots inside the playfield.
        assert!(!joined.contains('·'));
        let mut over = Game::new(21, 1);
        for _ in 0..200 {
            over.tick(&[Input::HardDrop]);
        }
        let joined = big(&over.view()).lines().join("\n");
        assert!(joined.contains("GAME OVER"));
        assert!(joined.contains("restart"));
    }

    #[test]
    fn a_larger_terminal_centers_the_layout() {
        let view = view_of(1);
        let small = compose(&view, MIN_WIDTH, MIN_HEIGHT);
        let large = compose(&view, 80, 30);
        for y in 0..MIN_HEIGHT {
            for x in 0..MIN_WIDTH {
                assert_eq!(small.get(x, y), large.get(x + 12, y + 3));
            }
        }
    }

    #[test]
    fn without_a_previous_frame_every_cell_is_a_change() {
        let frame = big(&view_of(1));
        let runs = changed_runs(None, &frame);
        let total: usize = runs.iter().map(|r| r.cells.len()).sum();
        assert_eq!(total, 56 * 24);
    }

    #[test]
    fn an_identical_frame_has_no_changes() {
        let frame = big(&view_of(1));
        assert!(changed_runs(Some(&frame), &frame.clone()).is_empty());
    }

    #[test]
    fn a_different_size_forces_a_full_redraw() {
        let a = Frame::new(10, 5);
        let b = Frame::new(11, 5);
        let total: usize = changed_runs(Some(&a), &b)
            .iter()
            .map(|r| r.cells.len())
            .sum();
        assert_eq!(total, 55);
    }

    #[test]
    fn only_changed_cells_are_reported_in_runs() {
        let a = Frame::new(10, 3);
        let mut b = a.clone();
        let cell = Cell {
            ch: 'x',
            ..Cell::BLANK
        };
        b.set(2, 1, cell);
        b.set(3, 1, cell);
        b.set(7, 1, cell);
        b.set(0, 2, cell);
        let runs = changed_runs(Some(&a), &b);
        assert_eq!(
            runs,
            vec![
                Run {
                    x: 2,
                    y: 1,
                    cells: vec![cell, cell]
                },
                Run {
                    x: 7,
                    y: 1,
                    cells: vec![cell]
                },
                Run {
                    x: 0,
                    y: 2,
                    cells: vec![cell]
                },
            ]
        );
    }

    #[test]
    fn a_game_step_changes_only_a_few_cells() {
        let mut game = Game::new(1, 1);
        let before = big(&game.view());
        game.tick(&[Input::Left]);
        let after = big(&game.view());
        let changed: usize = changed_runs(Some(&before), &after)
            .iter()
            .map(|r| r.cells.len())
            .sum();
        assert!(changed > 0 && changed < 40, "{changed} cells changed");
    }

    #[test]
    fn present_writes_nothing_visible_for_an_unchanged_frame() {
        let frame = big(&view_of(1));
        let mut out: Vec<u8> = Vec::new();
        present(&mut out, Some(&frame), &frame).unwrap();
        let text = String::from_utf8_lossy(&out);
        assert!(!text.contains('█') && !text.contains('·'));
    }

    #[test]
    fn present_clears_and_draws_text_on_the_first_frame() {
        let frame = big(&view_of(1));
        let mut out: Vec<u8> = Vec::new();
        present(&mut out, None, &frame).unwrap();
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("\u{1b}[2J"));
        assert!(text.contains("HOLD"));
        assert!(text.contains('█'));
    }
}
