use crate::{
    board::Board,
    bots::eval::evaluation::Score,
    types::{
        bitboard::BitBoard,
        piece::{Color, Pieces},
        square::Square,
    },
};

static PASSED_PAWN_MG: [i32; 8] = [0, 2, 3, 5, 10, 15, 25, 0];
static PASSED_PAWN_EG: [i32; 8] = [0, 3, 7, 13, 22, 33, 50, 0];

pub struct Pawns {
    passed_pawn_masks: [[BitBoard; 64]; 2],
}

impl Default for Pawns {
    fn default() -> Self {
        let mut passed_pawn_masks = [[BitBoard::zeros(); 64]; 2];

        for square_i in 0..64 {
            let square = Square::new(square_i);
            let square_rank = square.get_rank();
            let square_file = square.get_file();

            if [0, 7].contains(&square_rank) {
                continue;
            }

            for i in [-1, 0, 1] {
                if !(0..8).contains(&((square_file as i8) + i)) {
                    continue;
                }
                let new_file = ((square_file as i8) + i) as u8;
                for rank_i in square_rank + 1..8 {
                    let new_square = Square::new(rank_i * 8 + new_file);
                    passed_pawn_masks[Color::WHITE][square_i as usize].set_one(&new_square);
                }
                for rank_i in 1..square_rank {
                    let new_square = Square::new(rank_i * 8 + new_file);
                    passed_pawn_masks[Color::BLACK][square_i as usize].set_one(&new_square);
                }
            }
        }

        Self { passed_pawn_masks }
    }
}

impl Pawns {
    pub fn calculate_score(&self, board: &Board) -> Score {
        let mut mg: [i32; 2] = [0; 2];
        let mut eg: [i32; 2] = [0; 2];
        for color in [Color::WHITE, Color::BLACK] {
            let enemy_pawns = board.pieces[color ^ 1][Pieces::PAWN];
            let my_pawns = board.pieces[color][Pieces::PAWN];

            for pawn_square in my_pawns.get_ones() {
                if (self.passed_pawn_masks[color][pawn_square.as_usize()] & enemy_pawns).is_empty()
                {
                    let rank = if color == Color::WHITE {
                        pawn_square.get_rank() as usize
                    } else {
                        7 - pawn_square.get_rank() as usize
                    };

                    mg[color] += PASSED_PAWN_MG[rank];
                    eg[color] += PASSED_PAWN_EG[rank];
                }
            }
        }
        let mg_score = mg[board.state.turn] - mg[board.state.opponent];
        let eg_score = eg[board.state.turn] - eg[board.state.opponent];
        Score::new(mg_score, eg_score)
    }
}
