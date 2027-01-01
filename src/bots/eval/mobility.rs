use crate::{
    board::Board,
    bots::eval::evaluation::Score,
    moves::{
        move_mask_gen::MoveGenMasks,
        moves_calculation::{bishop_attacks, rook_attacks},
    },
    types::{
        bitboard::BitBoard,
        piece::{Color, Pieces},
    },
};

const MOBILITY_SCORES_EG: [i32; 4] = [2, 4, 5, 4];
const MOBILITY_SCORES_MG: [i32; 4] = [1, 2, 5, 4];
const MOBILITY_SCORE_ADJUSTMENT: [i32; 4] = [12, 6, 5, 3];

pub fn calculate_mobility_score(board: &Board, move_gen_masks: &MoveGenMasks) -> Score {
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

        for piece in [Pieces::KNIGHT, Pieces::BISHOP, Pieces::ROOK, Pieces::QUEEN] {
            for square in board.pieces[color][piece].get_ones() {
                let attacks = match piece {
                    Pieces::KNIGHT => move_gen_masks.knight_moves[square.as_usize()],
                    Pieces::BISHOP => bishop_attacks(&square, board.all_pieces, move_gen_masks),
                    Pieces::ROOK => rook_attacks(&square, board.all_pieces, move_gen_masks),
                    Pieces::QUEEN => {
                        bishop_attacks(&square, board.all_pieces, move_gen_masks)
                            | rook_attacks(&square, board.all_pieces, move_gen_masks)
                    }
                    _ => unreachable!(),
                };
                let n_moves =
                    (attacks & targets).count_ones() as i32 - MOBILITY_SCORE_ADJUSTMENT[piece];

                mg[color] += n_moves * MOBILITY_SCORES_MG[piece];
                eg[color] += n_moves * MOBILITY_SCORES_EG[piece];
            }
        }
    }

    Score::from_mg_eg_arrays(mg, eg, board.state.turn)
}
