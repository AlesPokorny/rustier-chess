use crate::{
    board::Board,
    bots::eval::evaluation::Score,
    types::{
        bitboard::BitBoard,
        piece::{Color, Pieces},
        square::Square,
    },
};

pub struct KingSafety {
    pawn_shield_close_masks: [[BitBoard; 64]; 2],
    pawn_shield_far_masks: [[BitBoard; 64]; 2],
}

impl Default for KingSafety {
    fn default() -> Self {
        let mut pawn_shield_close_masks = [[BitBoard::zeros(); 64]; 2];
        let mut pawn_shield_far_masks = [[BitBoard::zeros(); 64]; 2];

        for color in [Color::WHITE, Color::BLACK] {
            let direction = if color == Color::WHITE { 1 } else { -1 };
            for king_relative_rank in 0..=1 {
                let king_rank = if color == Color::WHITE {
                    king_relative_rank
                } else {
                    7 - king_relative_rank
                };

                for king_file in 0..8 {
                    if (3..=4).contains(&king_file) {
                        continue;
                    }

                    let king_square = Square::from_file_and_rank(king_file as u8, king_rank as u8);

                    for file_offset in -1..=1 {
                        let pawn_file = king_file + file_offset;

                        if !(0..8).contains(&pawn_file) {
                            continue;
                        }

                        for pawn_rank_offset in 1..=2 {
                            let pawn_rank = direction * pawn_rank_offset + king_rank;
                            let pawn_square =
                                Square::from_file_and_rank(pawn_file as u8, pawn_rank as u8);

                            if pawn_rank_offset == 1 {
                                pawn_shield_close_masks[color][king_square.as_usize()]
                                    .set_one(&pawn_square);
                            } else {
                                pawn_shield_far_masks[color][king_square.as_usize()]
                                    .set_one(&pawn_square);
                            }
                        }
                    }
                }
            }
        }

        Self {
            pawn_shield_close_masks,
            pawn_shield_far_masks,
        }
    }
}

impl KingSafety {
    pub fn calculate_score(&self, board: &Board) -> Score {
        let mut mg = [0; 2];
        let eg = [0; 2];

        for color in [Color::WHITE, Color::BLACK] {
            let king_position = board.pieces[color][Pieces::KING].get_one();
            let my_pawns = board.pieces[color][Pieces::PAWN];
            let pawn_shield_close_mask =
                self.pawn_shield_close_masks[color][king_position.as_usize()];
            let pawn_shield_far_mask = self.pawn_shield_far_masks[color][king_position.as_usize()];

            mg[color] += 10 * (pawn_shield_close_mask & my_pawns).count_ones() as i32
                + 5 * (pawn_shield_far_mask & my_pawns).count_ones() as i32;
        }

        Score::from_mg_eg_arrays(mg, eg, board.state.turn)
    }
}
