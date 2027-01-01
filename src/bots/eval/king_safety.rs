use crate::{
    board::Board,
    bots::eval::{attacks::Attacks, evaluation::Score, utils::get_neighboring_and_own_files},
    moves::move_mask_gen::MoveGenMasks,
    types::{
        bitboard::BitBoard,
        piece::{Color, Pieces},
        square::Square,
    },
};

const ATTACKER_POINTS: [i32; 4] = [5, 3, 2, 2];

pub struct KingSafety {
    pawn_shield_close_masks: [[BitBoard; 64]; 2],
    pawn_shield_far_masks: [[BitBoard; 64]; 2],
    king_zone_masks: [[BitBoard; 64]; 2],
}

impl KingSafety {
    pub fn new(move_gen_masks: &MoveGenMasks) -> Self {
        let mut pawn_shield_close_masks = [[BitBoard::zeros(); 64]; 2];
        let mut pawn_shield_far_masks = [[BitBoard::zeros(); 64]; 2];
        let mut king_zone_masks = [[BitBoard::zeros(); 64]; 2];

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

                    let king_square = Square::from_file_and_rank(king_file, king_rank as u8);

                    for pawn_file in get_neighboring_and_own_files(king_file) {
                        for pawn_rank_offset in 1..=2 {
                            let pawn_rank = direction * pawn_rank_offset + king_rank;
                            let pawn_square =
                                Square::from_file_and_rank(pawn_file, pawn_rank as u8);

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

            for (square_i, move_mask) in move_gen_masks.king_moves.iter().enumerate() {
                let mut mask = *move_mask;
                let square = Square::new(square_i as u8);
                mask.set_one(&square);
                let file = square.get_file();
                let rank = square.get_rank();
                let further_rank = rank as i8 + 2 * direction;

                if (0..8).contains(&further_rank) {
                    for new_file in get_neighboring_and_own_files(file) {
                        mask.set_one(&Square::from_file_and_rank(new_file, further_rank as u8));
                    }
                }

                king_zone_masks[color][square_i] = mask;
            }
        }

        Self {
            pawn_shield_close_masks,
            pawn_shield_far_masks,
            king_zone_masks,
        }
    }

    pub fn calculate_score(&self, board: &Board, attacks: &Attacks) -> Score {
        let mut mg = [0; 2];
        let eg = [0; 2];

        self.calculate_pawn_shield_score(board, &mut mg);
        self.calculate_king_zone_attacks(board, attacks, &mut mg);

        Score::from_mg_eg_arrays(mg, eg, board.state.turn)
    }

    fn calculate_pawn_shield_score(&self, board: &Board, mg: &mut [i32; 2]) {
        for color in [Color::WHITE, Color::BLACK] {
            let king_position = board.pieces[color][Pieces::KING].get_one();
            let my_pawns = board.pieces[color][Pieces::PAWN];
            let pawn_shield_close_mask =
                self.pawn_shield_close_masks[color][king_position.as_usize()];
            let pawn_shield_far_mask = self.pawn_shield_far_masks[color][king_position.as_usize()];

            mg[color] += 10 * (pawn_shield_close_mask & my_pawns).count_ones() as i32
                + 5 * (pawn_shield_far_mask & my_pawns).count_ones() as i32;
        }
    }

    fn calculate_king_zone_attacks(&self, board: &Board, attacks: &Attacks, mg: &mut [i32; 2]) {
        for color in [Color::WHITE, Color::BLACK] {
            let king_position = board.pieces[color][Pieces::KING].get_one();
            let mut attacker_points = 0;
            let mut n_attackers = 0;
            for (piece, attack_mask) in attacks.of(color ^ 1) {
                if (self.king_zone_masks[color][king_position.as_usize()] & *attack_mask).is_empty()
                {
                    continue;
                }
                attacker_points += ATTACKER_POINTS[*piece];
                n_attackers += 1;
            }
            if n_attackers < 2 {
                continue;
            }
            mg[color] -= attacker_points * attacker_points / 4
        }
    }
}
