use zf_core::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stone {
    Black,
    White,
}

#[derive(Debug, Clone)]
pub struct Gomoku {
    pub size: usize,
    pub board: Vec<Vec<Option<Stone>>>,
    pub turn: Stone,
    pub winner: Option<Stone>,
}

impl Gomoku {
    pub fn new(size: usize) -> Result<Self> {
        if size < 5 {
            return Err(zf_core::Error::InvalidRequest(
                "board must be at least 5x5".into(),
            ));
        }
        Ok(Self {
            size,
            board: vec![vec![None; size]; size],
            turn: Stone::Black,
            winner: None,
        })
    }

    pub fn place(&mut self, row: usize, col: usize) -> Result<()> {
        if self.winner.is_some() {
            return Err(Error::InvalidRequest("game is already over".into()));
        }
        if row >= self.size || col >= self.size {
            return Err(Error::InvalidRequest("move is outside the board".into()));
        }
        if self.board[row][col].is_some() {
            return Err(Error::InvalidRequest("cell is occupied".into()));
        }
        let stone = self.turn;
        self.board[row][col] = Some(stone);
        if self.has_five(row, col, stone) {
            self.winner = Some(stone);
        } else {
            self.turn = match stone {
                Stone::Black => Stone::White,
                Stone::White => Stone::Black,
            };
        }
        Ok(())
    }

    pub fn ai_move(&self) -> Option<(usize, usize)> {
        let mut best = None;
        let mut best_score = i32::MIN;
        for row in 0..self.size {
            for col in 0..self.size {
                if self.board[row][col].is_some() {
                    continue;
                }
                let score = self.score_cell(row, col, self.turn) * 10
                    + self.score_cell(row, col, self.opponent(self.turn));
                if score > best_score {
                    best_score = score;
                    best = Some((row, col));
                }
            }
        }
        best
    }

    fn has_five(&self, row: usize, col: usize, stone: Stone) -> bool {
        for (dr, dc) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
            let mut count = 1;
            for sign in [-1, 1] {
                let mut r = row as i32 + dr * sign;
                let mut c = col as i32 + dc * sign;
                while r >= 0 && c >= 0 && r < self.size as i32 && c < self.size as i32 {
                    if self.board[r as usize][c as usize] == Some(stone) {
                        count += 1;
                        r += dr * sign;
                        c += dc * sign;
                    } else {
                        break;
                    }
                }
            }
            if count >= 5 {
                return true;
            }
        }
        false
    }

    fn score_cell(&self, row: usize, col: usize, stone: Stone) -> i32 {
        let mut score = 0;
        for (dr, dc) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
            let mut count = 0;
            for sign in [-1, 1] {
                let mut r = row as i32 + dr * sign;
                let mut c = col as i32 + dc * sign;
                while r >= 0 && c >= 0 && r < self.size as i32 && c < self.size as i32 {
                    if self.board[r as usize][c as usize] == Some(stone) {
                        count += 1;
                        r += dr * sign;
                        c += dc * sign;
                    } else {
                        break;
                    }
                }
            }
            score += count * count;
        }
        score
    }

    fn opponent(&self, stone: Stone) -> Stone {
        match stone {
            Stone::Black => Stone::White,
            Stone::White => Stone::Black,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_in_a_row_wins() {
        let mut game = Gomoku::new(7).unwrap();
        for col in 0..5 {
            game.place(0, col).unwrap();
            if col < 4 {
                game.place(1, col).unwrap();
            }
        }
        assert_eq!(game.winner, Some(Stone::Black));
    }
}
