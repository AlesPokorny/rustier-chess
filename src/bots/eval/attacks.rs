use crate::{
    board::Board,
    moves::{
        move_mask_gen::MoveGenMasks,
        moves_calculation::{bishop_attacks, rook_attacks},
    },
    types::{
        bitboard::BitBoard,
        piece::{Color, Pieces},
    },
};

const MAX_PIECES: usize = 16;

pub struct Attacks {
    pieces: [[(usize, BitBoard); MAX_PIECES]; 2],
    counts: [usize; 2],
}

impl Attacks {
    pub fn new(board: &Board, move_gen_masks: &MoveGenMasks) -> Self {
        let mut pieces = [[(0, BitBoard::zeros()); MAX_PIECES]; 2];
        let mut counts = [0; 2];

        for color in [Color::WHITE, Color::BLACK] {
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

                    pieces[color][counts[color]] = (piece, attacks);
                    counts[color] += 1;
                }
            }
        }

        Self { pieces, counts }
    }

    pub fn of(&self, color: usize) -> &[(usize, BitBoard)] {
        &self.pieces[color][..self.counts[color]]
    }
}
