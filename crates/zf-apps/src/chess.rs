use zf_core::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Red,
    Black,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChessPiece {
    General,
    Advisor,
    Elephant,
    Horse,
    Rook,
    Cannon,
    Pawn,
}

#[derive(Debug, Clone)]
pub struct ChineseChess {
    pub board: Vec<Vec<Option<(Side, ChessPiece)>>>,
    pub turn: Side,
}

impl ChineseChess {
    pub fn new() -> Self {
        let mut board = vec![vec![None; 9]; 10];
        let back = [
            ChessPiece::Rook,
            ChessPiece::Horse,
            ChessPiece::Elephant,
            ChessPiece::Advisor,
            ChessPiece::General,
            ChessPiece::Advisor,
            ChessPiece::Elephant,
            ChessPiece::Horse,
            ChessPiece::Rook,
        ];
        for (col, piece) in back.into_iter().enumerate() {
            board[0][col] = Some((Side::Black, piece));
            board[9][col] = Some((Side::Red, piece));
        }
        for col in [1, 7] {
            board[2][col] = Some((Side::Black, ChessPiece::Cannon));
            board[7][col] = Some((Side::Red, ChessPiece::Cannon));
        }
        for col in (0..9).step_by(2) {
            board[3][col] = Some((Side::Black, ChessPiece::Pawn));
            board[6][col] = Some((Side::Red, ChessPiece::Pawn));
        }
        Self {
            board,
            turn: Side::Red,
        }
    }

    pub fn play(&mut self, from: (usize, usize), to: (usize, usize)) -> Result<()> {
        let piece = self.board[from.0][from.1]
            .ok_or_else(|| Error::InvalidRequest("empty source".into()))?;
        if piece.0 != self.turn {
            return Err(Error::InvalidRequest("wrong side".into()));
        }
        if let Some(target) = self.board[to.0][to.1] {
            if target.0 == piece.0 {
                return Err(Error::InvalidRequest("cannot capture own piece".into()));
            }
        }
        if !self.legal_shape(piece.1, from, to) {
            return Err(Error::InvalidRequest("illegal piece movement".into()));
        }
        self.board[to.0][to.1] = Some(piece);
        self.board[from.0][from.1] = None;
        self.turn = match self.turn {
            Side::Red => Side::Black,
            Side::Black => Side::Red,
        };
        Ok(())
    }

    fn legal_shape(&self, piece: ChessPiece, from: (usize, usize), to: (usize, usize)) -> bool {
        let dr = to.0 as i32 - from.0 as i32;
        let dc = to.1 as i32 - from.1 as i32;
        match piece {
            ChessPiece::Rook => dr == 0 || dc == 0,
            ChessPiece::Horse => {
                (dr.abs() == 2 && dc.abs() == 1) || (dr.abs() == 1 && dc.abs() == 2)
            }
            ChessPiece::Elephant => dr.abs() == 2 && dc.abs() == 2,
            ChessPiece::Advisor => dr.abs() == 1 && dc.abs() == 1,
            ChessPiece::General => (dr.abs() == 1 && dc == 0) || (dc.abs() == 1 && dr == 0),
            ChessPiece::Pawn => {
                if dr == -1 {
                    true
                } else {
                    dc.abs() == 1 && dr == 0
                }
            }
            ChessPiece::Cannon => dr == 0 || dc == 0,
        }
    }
}

impl Default for ChineseChess {
    fn default() -> Self {
        Self::new()
    }
}
