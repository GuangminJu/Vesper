use zf_core::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stone {
    Black,
    White,
}

#[derive(Debug, Clone)]
pub struct GoBoard {
    pub size: usize,
    pub board: Vec<Vec<Option<Stone>>>,
}

impl GoBoard {
    pub fn new(size: usize) -> Result<Self> {
        if size < 3 {
            return Err(Error::InvalidRequest("board must be at least 3x3".into()));
        }
        Ok(Self {
            size,
            board: vec![vec![None; size]; size],
        })
    }

    pub fn play(&mut self, row: usize, col: usize, stone: Stone) -> Result<Vec<(usize, usize)>> {
        if row >= self.size || col >= self.size || self.board[row][col].is_some() {
            return Err(Error::InvalidRequest("illegal move".into()));
        }
        self.board[row][col] = Some(stone);
        let opponent = match stone {
            Stone::Black => Stone::White,
            Stone::White => Stone::Black,
        };
        let mut captured = Vec::new();
        for (dr, dc) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let nr = row as i32 + dr;
            let nc = col as i32 + dc;
            if nr >= 0 && nc >= 0 && nr < self.size as i32 && nc < self.size as i32 {
                let group = self.group(nr as usize, nc as usize, opponent);
                if !group.is_empty() && self.liberties(&group).is_empty() {
                    for (r, c) in &group {
                        self.board[*r][*c] = None;
                        captured.push((*r, *c));
                    }
                }
            }
        }
        Ok(captured)
    }

    fn group(&self, row: usize, col: usize, stone: Stone) -> Vec<(usize, usize)> {
        let mut group = Vec::new();
        let mut stack = vec![(row, col)];
        let mut seen = std::collections::HashSet::from([(row, col)]);
        while let Some((r, c)) = stack.pop() {
            if self.board[r][c] != Some(stone) {
                continue;
            }
            group.push((r, c));
            for (dr, dc) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let nr = r as i32 + dr;
                let nc = c as i32 + dc;
                if nr >= 0 && nc >= 0 && nr < self.size as i32 && nc < self.size as i32 {
                    let next = (nr as usize, nc as usize);
                    if seen.insert(next) {
                        stack.push(next);
                    }
                }
            }
        }
        group
    }

    fn liberties(&self, group: &[(usize, usize)]) -> Vec<(usize, usize)> {
        let mut liberties = Vec::new();
        for (row, col) in group {
            for (dr, dc) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let nr = *row as i32 + dr;
                let nc = *col as i32 + dc;
                if nr >= 0 && nc >= 0 && nr < self.size as i32 && nc < self.size as i32 {
                    let next = (nr as usize, nc as usize);
                    if self.board[next.0][next.1].is_none() {
                        liberties.push(next);
                    }
                }
            }
        }
        liberties
    }
}
