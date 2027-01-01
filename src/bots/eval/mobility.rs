use crate::{
    board::Board,
    bots::eval::{attacks::Attacks, evaluation::Score},
    moves::move_mask_gen::MoveGenMasks,
    types::{
        bitboard::BitBoard,
        piece::{Color, Pieces},
    },
};

const MOBILITY_SCORES_EG: [i32; 4] = [2, 4, 5, 4];
const MOBILITY_SCORES_MG: [i32; 4] = [1, 2, 5, 4];
const MOBILITY_SCORE_ADJUSTMENT: [i32; 4] = [12, 6, 5, 3];

pub fn calculate_mobility_score(
    board: &Board,
    move_gen_masks: &MoveGenMasks,
    attacks: &Attacks,
) -> Score {
    let mut mg: [i32; 2] = [0; 2];
    let mut eg: [i32; 2] = [0; 2];

    for color in [Color::WHITE, Color::BLACK] {
        let mut targets = !board.colors[color];
        let mut enemy_pawn_attacks = BitBoard::zeros();

        for enemy_pawn_square in board.pieces[color ^ 1][Pieces::PAWN].get_ones() {
            enemy_pawn_attacks |=
                move_gen_masks.pawn_attacks[color ^ 1][enemy_pawn_square.as_usize()];
        }

        targets &= !enemy_pawn_attacks;

        for &(piece, piece_attacks) in attacks.of(color) {
            let n_moves =
                (piece_attacks & targets).count_ones() as i32 - MOBILITY_SCORE_ADJUSTMENT[piece];

            mg[color] += n_moves * MOBILITY_SCORES_MG[piece];
            eg[color] += n_moves * MOBILITY_SCORES_EG[piece];
        }
    }

    Score::from_mg_eg_arrays(mg, eg, board.state.turn)
}
